//! Media metadata is event-driven, with bounded retries for delayed artwork.
use std::{
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
    sync::{
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
        Arc,
    },
    time::{Duration, Instant},
};
use windows::{
    core::{Result, HSTRING},
    Foundation::TypedEventHandler,
    Media::Control::*,
    Storage::Streams::DataReader,
    Win32::UI::Shell::{IShellItem, SHCreateItemFromParsingName, SIGDN_NORMALDISPLAY},
};
use windows_sys::{
    core::BOOL,
    Win32::{
        Foundation::{HWND, LPARAM},
        UI::WindowsAndMessaging::*,
    },
};

type Session = GlobalSystemMediaTransportControlsSession;
type Properties = GlobalSystemMediaTransportControlsSessionMediaProperties;
type Manager = GlobalSystemMediaTransportControlsSessionManager;
type Status = GlobalSystemMediaTransportControlsSessionPlaybackStatus;

#[link(name = "combase", kind = "raw-dylib")]
unsafe extern "system" {
    fn RoInitialize(kind: u32) -> i32;
    fn RoUninitialize();
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Service {
    Spotify,
    YouTubeMusic,
    YouTube,
}

impl Service {
    pub fn label(self) -> &'static str {
        match self {
            Self::Spotify => "Spotify",
            Self::YouTubeMusic => "YouTube Music",
            Self::YouTube => "YouTube",
        }
    }
}

pub type Priority = [Service; 3];
pub const DEFAULT_PRIORITY: Priority = [Service::YouTubeMusic, Service::YouTube, Service::Spotify];

#[derive(Clone, Default, PartialEq)]
pub struct Media {
    pub session: u64,
    pub source: String,
    pub audio_app: String,
    pub title: String,
    pub artist: String,
    pub playing: bool,
    pub position: i64,
    pub duration: i64,
    pub cover: Arc<[u8]>,
}

pub enum Command {
    Previous,
    Toggle,
    Next,
    SetPriority(Priority),
}

enum Event {
    Sessions,
    Changed(u64, bool),
    KickCover(Track, Vec<u8>),
    Command(Command),
}

struct Bound {
    id: u64,
    session: Session,
    app: String,
    service: Option<Service>,
    inferred: Option<Service>,
    props: Option<Properties>,
    track: Track,
    dirty: bool,
    properties: Option<i64>,
    playback: Option<i64>,
    timeline: Option<i64>,
}

impl Bound {
    fn new(id: u64, session: Session, events: &Sender<Event>) -> Self {
        let app = session
            .SourceAppUserModelId()
            .map(|id| id.to_string())
            .unwrap_or_default();
        let properties = events.clone();
        let playback = events.clone();
        let timeline = events.clone();
        Self {
            id,
            properties: session
                .MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| {
                    let _ = properties.send(Event::Changed(id, true));
                    Ok(())
                }))
                .ok(),
            playback: session
                .PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| {
                    let _ = playback.send(Event::Changed(id, false));
                    Ok(())
                }))
                .ok(),
            timeline: session
                .TimelinePropertiesChanged(&TypedEventHandler::new(move |_, _| {
                    let _ = timeline.send(Event::Changed(id, false));
                    Ok(())
                }))
                .ok(),
            service: application_service(&app),
            inferred: None,
            app,
            session,
            props: None,
            track: Track::default(),
            dirty: true,
        }
    }

    fn refresh(&mut self) {
        if let Ok(props) = self
            .session
            .TryGetMediaPropertiesAsync()
            .and_then(|operation| operation.join())
        {
            self.track = Track {
                session: self.id,
                title: props.Title().map(|s| s.to_string()).unwrap_or_default(),
                artist: props.Artist().map(|s| s.to_string()).unwrap_or_default(),
                album: props
                    .AlbumTitle()
                    .map(|s| s.to_string())
                    .unwrap_or_default(),
            };
            self.props = Some(props);
            self.inferred = service_for(self);
        }
    }
}

impl Drop for Bound {
    fn drop(&mut self) {
        if let Some(token) = self.properties {
            let _ = self.session.RemoveMediaPropertiesChanged(token);
        }
        if let Some(token) = self.playback {
            let _ = self.session.RemovePlaybackInfoChanged(token);
        }
        if let Some(token) = self.timeline {
            let _ = self.session.RemoveTimelinePropertiesChanged(token);
        }
    }
}

#[derive(Clone, Default, PartialEq, Eq)]
struct Track {
    session: u64,
    title: String,
    artist: String,
    album: String,
}

impl Track {
    fn same_item(&self, other: &Self) -> bool {
        self.session == other.session
            && self.title == other.title
            && self.artist == other.artist
            && (self.album == other.album || self.album.is_empty() || other.album.is_empty())
    }
}

fn service_marker(text: &str) -> Option<Service> {
    match text.trim().to_lowercase().as_str() {
        "spotify" | "spotify.exe" | "open.spotify.com" => Some(Service::Spotify),
        "youtube music" | "youtubemusic" | "music.youtube.com" => Some(Service::YouTubeMusic),
        "youtube" | "youtube.com" | "www.youtube.com" => Some(Service::YouTube),
        _ => None,
    }
}

fn named_source(text: &str) -> Option<Service> {
    service_marker(text).or_else(|| {
        text.rsplit(['|', '–', '—'])
            .flat_map(|part| part.rsplit(" - "))
            .find_map(service_marker)
    })
}

fn application_service(app: &str) -> Option<Service> {
    if let Some(service) = service_marker(app) {
        return Some(service);
    }
    if app
        .to_ascii_lowercase()
        .starts_with("spotifyab.spotifymusic_")
    {
        return Some(Service::Spotify);
    }
    if app.is_empty() || browser_executable(app).is_some() || app.ends_with(".exe") {
        return None;
    }
    let path = HSTRING::from(format!("shell:AppsFolder\\{app}"));
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(&path, None).ok()?;
        let name = item.GetDisplayName(SIGDN_NORMALDISPLAY).ok()?;
        let service = name.to_string().ok().and_then(|name| service_marker(&name));
        windows::Win32::System::Com::CoTaskMemFree(Some(name.0.cast()));
        service
    }
}

pub(crate) fn browser_executable(app: &str) -> Option<&'static str> {
    let app = app.to_ascii_lowercase();
    [
        ("chrome", "chrome.exe"),
        ("msedge", "msedge.exe"),
        ("firefox", "firefox.exe"),
        ("brave", "brave.exe"),
        ("vivaldi", "vivaldi.exe"),
        ("opera", "opera.exe"),
    ]
    .into_iter()
    .find_map(|(name, executable)| (app == executable || app == name).then_some(executable))
}

fn browser_window_source(app: &str, track: &Track) -> Option<Service> {
    let executable = browser_executable(app)?;
    let title = track.title.trim().to_lowercase();
    if title.chars().count() < 3 {
        return None;
    }
    struct Search<'a> {
        title: &'a str,
        executable: &'a str,
        service: Option<Service>,
        ambiguous: bool,
    }
    unsafe extern "system" fn visit(hwnd: HWND, data: LPARAM) -> BOOL {
        let search = &mut *(data as *mut Search<'_>);
        let mut text = [0; 768];
        let len = GetWindowTextW(hwnd, text.as_mut_ptr(), text.len() as i32);
        if len <= 0 {
            return 1;
        }
        let caption = String::from_utf16_lossy(&text[..len as usize]);
        let caption_lower = caption.to_lowercase();
        if !caption_lower
            .strip_prefix(search.title)
            .is_some_and(|suffix| {
                suffix.is_empty() || suffix.starts_with([' ', '-', '–', '—', '|'])
            })
        {
            return 1;
        }
        let Some(service) = named_source(&caption) else {
            return 1;
        };
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if super::tray_icons::process_path(pid).is_some_and(|path| {
            path.rsplit(['\\', '/'])
                .next()
                .is_some_and(|name| name.eq_ignore_ascii_case(search.executable))
        }) {
            if search.service.is_some_and(|previous| previous != service) {
                search.ambiguous = true;
                return 0;
            }
            search.service = Some(service);
        }
        1
    }
    let mut search = Search {
        title: &title,
        executable,
        service: None,
        ambiguous: false,
    };
    unsafe {
        EnumWindows(Some(visit), &mut search as *mut _ as LPARAM);
    }
    if search.ambiguous {
        None
    } else {
        search.service
    }
}

fn service_for(bound: &Bound) -> Option<Service> {
    bound
        .service
        .or_else(|| service_marker(&bound.track.artist))
        .or_else(|| {
            bound
                .props
                .as_ref()
                .and_then(|p| p.Subtitle().ok())
                .and_then(|s| named_source(&s.to_string()))
        })
        .or_else(|| {
            browser_executable(&bound.app)?;
            named_source(&bound.track.title)
                .or_else(|| browser_window_source(&bound.app, &bound.track))
        })
}

fn rank(
    playing: bool,
    service: Option<Service>,
    current: bool,
    selected: bool,
    priority: Priority,
) -> (bool, usize, bool, bool) {
    let order = service
        .and_then(|service| priority.iter().position(|value| *value == service))
        .unwrap_or(priority.len());
    (!playing, order, !current, !selected)
}

fn read_cover(props: &Properties) -> Result<Arc<[u8]>> {
    const LIMIT: u64 = 16 * 1024 * 1024;
    let stream = props.Thumbnail()?.OpenReadAsync()?.join()?;
    let size = stream.Size()?;
    if size == 0 || size > LIMIT {
        return Ok(Arc::default());
    }
    let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
    let count = reader.LoadAsync(size as u32)?.join()?;
    if u64::from(count) != size {
        return Ok(Arc::default());
    }
    let mut bytes = vec![0; count as usize];
    reader.ReadBytes(&mut bytes)?;
    Ok(bytes.into())
}

#[derive(Default)]
struct Cover {
    track: Track,
    image: Arc<[u8]>,
    last_good: HashMap<u64, (Track, u64)>,
    retry: usize,
    due: Option<Instant>,
}

impl Cover {
    fn update(&mut self, track: &Track, metadata_changed: bool, now: Instant) {
        let changed = !self.track.same_item(track);
        if changed {
            self.image = Arc::default();
        }
        if self.track != *track {
            self.track = track.clone();
        }
        if changed || (metadata_changed && self.due.is_none()) {
            self.retry = 0;
            self.due = (track.session != 0).then(|| now + Duration::from_millis(100));
        }
    }

    fn accept(&mut self, image: Arc<[u8]>) -> bool {
        if image.is_empty() {
            return false;
        }
        let mut hash = DefaultHasher::new();
        image.hash(&mut hash);
        let fingerprint = hash.finish();
        if self
            .last_good
            .get(&self.track.session)
            .is_some_and(|(old, previous)| {
                !old.same_item(&self.track)
                    && *previous == fingerprint
                    && (self.track.album.is_empty()
                        || self.track.album != old.album
                        || self.track.artist != old.artist)
            })
        {
            return false;
        }
        self.last_good
            .insert(self.track.session, (self.track.clone(), fingerprint));
        self.image = image;
        true
    }

    fn sample(&mut self, bound: &mut Bound) {
        // Re-query metadata on each retry: a thumbnail reference is a snapshot.
        bound.refresh();
        if !bound.track.same_item(&self.track) {
            self.update(&bound.track, true, Instant::now());
            return;
        }
        self.update(&bound.track, false, Instant::now());
        let image = bound
            .props
            .as_ref()
            .and_then(|props| read_cover(props).ok())
            .unwrap_or_default();
        let delays = [280, 620, 1200];
        self.due = if self.accept(image) {
            None
        } else {
            let next = delays
                .get(self.retry)
                .map(|delay| Instant::now() + Duration::from_millis(*delay));
            self.retry += 1;
            next
        };
    }
}

struct Worker {
    sessions: Vec<Bound>,
    next_id: u64,
    selected: Option<u64>,
    priority: Priority,
    cover: Cover,
    kick_request: Option<Track>,
    last: Media,
}

impl Worker {
    fn sync(&mut self, manager: &Manager, tx: &Sender<Event>) {
        let Ok(sessions) = manager.GetSessions() else {
            return;
        };
        let mut previous = std::mem::take(&mut self.sessions);
        for session in sessions {
            if let Some(index) = previous.iter().position(|bound| bound.session == session) {
                self.sessions.push(previous.remove(index));
            } else {
                self.next_id += 1;
                self.sessions.push(Bound::new(self.next_id, session, tx));
            }
        }
        self.cover
            .last_good
            .retain(|id, _| self.sessions.iter().any(|bound| bound.id == *id));
    }

    fn event(&mut self, event: Event, manager: &Manager, tx: &Sender<Event>) {
        match event {
            Event::Sessions => self.sync(manager, tx),
            Event::Changed(id, properties) => {
                if let Some(bound) = self.sessions.iter_mut().find(|bound| bound.id == id) {
                    bound.dirty |= properties;
                }
            }
            Event::KickCover(track, image) => {
                if self.kick_request.as_ref() == Some(&track) && self.cover.track == track {
                    self.cover.image = image.into();
                }
            }
            Event::Command(Command::SetPriority(priority)) => self.priority = priority,
            Event::Command(command) => {
                if let Some(bound) = self
                    .sessions
                    .iter()
                    .find(|bound| self.selected == Some(bound.id))
                {
                    let action = match command {
                        Command::Previous => bound.session.TrySkipPreviousAsync(),
                        Command::Toggle => bound.session.TryTogglePlayPauseAsync(),
                        Command::Next => bound.session.TrySkipNextAsync(),
                        Command::SetPriority(_) => return,
                    };
                    if let Ok(action) = action {
                        let _ = action.join();
                    }
                }
            }
        }
    }

    fn publish(&mut self, manager: &Manager, out: &Sender<Media>, tx: &Sender<Event>) -> bool {
        let current = manager.GetCurrentSession().ok();
        let mut best = None;
        for (index, bound) in self.sessions.iter_mut().enumerate() {
            if bound.dirty {
                bound.refresh();
            }
            let status = bound
                .session
                .GetPlaybackInfo()
                .and_then(|info| info.PlaybackStatus())
                .ok();
            let playing = status == Some(Status::Playing);
            if !playing
                && (bound.track.title.is_empty()
                    || matches!(status, Some(Status::Closed | Status::Stopped)))
            {
                continue;
            }
            let service = bound.inferred;
            let key = rank(
                playing,
                service,
                current.as_ref() == Some(&bound.session),
                self.selected == Some(bound.id),
                self.priority,
            );
            if best
                .as_ref()
                .is_none_or(|(previous, _, _, _)| key < *previous)
            {
                best = Some((key, index, playing, service));
            }
        }
        let mut data = Media::default();
        if let Some((_, index, playing, service)) = best {
            let bound = &mut self.sessions[index];
            self.selected = Some(bound.id);
            let now = Instant::now();
            self.cover.update(&bound.track, bound.dirty, now);
            let channel = browser_executable(&bound.app)
                .and_then(|_| super::kick::channel(&bound.track.title));
            if let Some(channel) = &channel {
                // Chromium's fallback image is its app icon, even when it is a valid PNG.
                self.cover.due = None;
                if self.kick_request.as_ref() != Some(&bound.track) {
                    let track = bound.track.clone();
                    self.kick_request = Some(track.clone());
                    let tx = tx.clone();
                    let channel = channel.clone();
                    std::thread::spawn(move || {
                        let image = super::kick::cover(&channel).unwrap_or_default();
                        let _ = tx.send(Event::KickCover(track, image));
                    });
                }
            } else {
                self.kick_request = None;
                if self.cover.due.is_some_and(|due| due <= now) {
                    self.cover.sample(bound);
                }
            }
            let timeline = bound.session.GetTimelineProperties().ok();
            data = Media {
                session: bound.id,
                source: if channel.is_some() {
                    "KICK".to_owned()
                } else {
                    service.map_or_else(|| bound.app.clone(), |service| service.label().to_owned())
                },
                audio_app: bound.app.clone(),
                title: bound.track.title.clone(),
                artist: bound.track.artist.clone(),
                playing,
                position: timeline
                    .as_ref()
                    .and_then(|t| t.Position().ok())
                    .map_or(0, |t| t.Duration),
                duration: timeline
                    .as_ref()
                    .and_then(|t| t.EndTime().ok())
                    .map_or(0, |t| t.Duration),
                cover: self.cover.image.clone(),
            };
        } else {
            self.selected = None;
            self.kick_request = None;
            self.cover.update(&Track::default(), false, Instant::now());
        }
        for bound in &mut self.sessions {
            bound.dirty = false;
        }
        if self.last == data {
            return true;
        }
        self.last = data.clone();
        out.send(data).is_ok()
    }
}

pub struct Commands(Sender<Event>);
impl Commands {
    pub fn send(&self, command: Command) {
        let _ = self.0.send(Event::Command(command));
    }
}

pub fn start(priority: Priority) -> (Receiver<Media>, Commands) {
    let (out, receiver) = mpsc::channel();
    let (tx, events) = mpsc::channel();
    let commands = Commands(tx.clone());
    std::thread::spawn(move || unsafe {
        if RoInitialize(1) < 0 {
            return;
        }
        let run = || -> Result<()> {
            let manager = Manager::RequestAsync()?.join()?;
            let sessions = tx.clone();
            let token = manager.SessionsChanged(&TypedEventHandler::new(move |_, _| {
                let _ = sessions.send(Event::Sessions);
                Ok(())
            }))?;
            let current = tx.clone();
            let current_token = manager
                .CurrentSessionChanged(&TypedEventHandler::new(move |_, _| {
                    let _ = current.send(Event::Sessions);
                    Ok(())
                }))
                .ok();
            let mut worker = Worker {
                sessions: Vec::new(),
                next_id: 0,
                selected: None,
                priority,
                cover: Cover::default(),
                kick_request: None,
                last: Media::default(),
            };
            worker.sync(&manager, &tx);
            while worker.publish(&manager, &out, &tx) {
                let result = match worker.cover.due {
                    Some(due) => events.recv_timeout(due.saturating_duration_since(Instant::now())),
                    None => events.recv().map_err(|_| RecvTimeoutError::Disconnected),
                };
                match result {
                    Ok(event) => {
                        worker.event(event, &manager, &tx);
                        for event in events.try_iter().take(64) {
                            worker.event(event, &manager, &tx);
                        }
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            }
            let _ = manager.RemoveSessionsChanged(token);
            if let Some(token) = current_token {
                let _ = manager.RemoveCurrentSessionChanged(token);
            }
            Ok(())
        };
        let _ = run();
        RoUninitialize();
    });
    (receiver, commands)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(title: &str, album: &str) -> Track {
        Track {
            session: 1,
            title: title.into(),
            artist: "Artist".into(),
            album: album.into(),
        }
    }

    #[test]
    fn a_late_thumbnail_never_reuses_the_previous_tracks_art() {
        let now = Instant::now();
        let mut state = Cover::default();
        state.update(&track("First", "Red album"), true, now);
        assert!(state.accept(Arc::from([1, 2])));
        state.update(&track("Second", "Blue album"), true, now);
        assert!(state.image.is_empty());
        assert!(!state.accept(Arc::from([1, 2])));
        assert!(!state.accept(Arc::default()));
        assert!(state.accept(Arc::from([3, 4])));
        assert_eq!(&*state.image, &[3, 4]);
    }

    #[test]
    fn tracks_on_the_same_album_can_share_art() {
        let now = Instant::now();
        let mut state = Cover::default();
        state.update(&track("First", "Album"), true, now);
        assert!(state.accept(Arc::from([1, 2])));
        state.update(&track("Second", "Album"), true, now);
        assert!(state.accept(Arc::from([1, 2])));
    }

    #[test]
    fn only_playing_sources_take_priority_over_another_playing_source() {
        let key = |playing, service, current| {
            rank(playing, Some(service), current, false, DEFAULT_PRIORITY)
        };
        assert!(key(true, Service::YouTubeMusic, false) < key(true, Service::YouTube, true));
        assert!(key(true, Service::YouTube, false) < key(true, Service::Spotify, true));
        assert!(key(true, Service::Spotify, false) < key(false, Service::YouTubeMusic, true));
        assert_eq!(
            named_source("Track - YouTube Music - Google Chrome"),
            Some(Service::YouTubeMusic)
        );
        assert_eq!(
            named_source("Video - YouTube - Google Chrome"),
            Some(Service::YouTube)
        );
    }
}
