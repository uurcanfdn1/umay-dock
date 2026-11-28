use super::*;

pub const WIDTH: f32 = 648.;
const BODY_HEIGHT: f32 = 414.;
pub const HEIGHT: f32 = BODY_HEIGHT;
const SCALE: f32 = 0.93;
const GRID_LEFT: f32 = -56.;
const GRID_RIGHT: f32 = 335.;
const DAY_WIDTH: f32 = (GRID_RIGHT - GRID_LEFT) / 7.;
const DAYS_TOP: f32 = 97.;
const WEEK_HEIGHT: f32 = 40.;
const FOOTER_TOP: f32 = 366.;
const BUTTON_HEIGHT: f32 = 32.;
const WEATHER_LEFT: f32 = 220.;

fn content_origin() -> (f32, f32) {
    (
        (hover::WIDE_NOTCH_WIDTH - WIDTH * SCALE) / 2.,
        32. + (hover::WIDE_NOTCH_HEIGHT - HEIGHT * SCALE) / 2.,
    )
}

pub fn content_point(x: f32, y: f32) -> (f32, f32) {
    let (left, top) = content_origin();
    ((x - left) / SCALE, (y - top) / SCALE)
}

pub unsafe fn place_content(c: &Canvas) {
    let (x, y) = content_origin();
    GdipTranslateWorldTransform(c.g, x, y, MatrixOrderPrepend);
    GdipScaleWorldTransform(c.g, SCALE, SCALE, MatrixOrderPrepend);
}
const MONTHS: [&str; 12] = [
    "Ocak", "Şubat", "Mart", "Nisan", "Mayıs", "Haziran", "Temmuz", "Ağustos", "Eylül", "Ekim",
    "Kasım", "Aralık",
];
const REMINDERS: [(Option<u16>, &str); 4] = [
    (None, "Yok"),
    (Some(0), "Zamanında"),
    (Some(15), "15 dk önce"),
    (Some(60), "1 saat önce"),
];
const MINUTE: u64 = 600_000_000;

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Date {
    year: u16,
    month: u16,
    day: u16,
}

impl Date {
    fn local() -> (Self, u64) {
        unsafe {
            let mut time = SYSTEMTIME::default();
            GetLocalTime(&mut time);
            let date = Self {
                year: time.wYear,
                month: time.wMonth,
                day: time.wDay,
            };
            (date, ticks(time).unwrap_or(0))
        }
    }

    fn time(self, hour: u16, minute: u16) -> SYSTEMTIME {
        SYSTEMTIME {
            wYear: self.year,
            wMonth: self.month,
            wDay: self.day,
            wHour: hour,
            wMinute: minute,
            ..SYSTEMTIME::default()
        }
    }

    fn shift(self, delta: i32) -> Self {
        let n = (i32::from(self.year) * 12 + i32::from(self.month) - 1 + delta)
            .clamp(1601 * 12, 9999 * 12 + 11);
        Self {
            year: (n / 12) as u16,
            month: (n % 12 + 1) as u16,
            day: 1,
        }
    }

    fn days(self) -> u16 {
        match self.month {
            2 if self.year % 4 == 0 && (self.year % 100 != 0 || self.year % 400 == 0) => 29,
            2 => 28,
            4 | 6 | 9 | 11 => 30,
            _ => 31,
        }
    }

    fn offset(self) -> usize {
        // The FILETIME epoch, 1 January 1601, was a Monday.
        (ticks(Self { day: 1, ..self }.time(0, 0)).unwrap_or_default() / (MINUTE * 1440) % 7)
            as usize
    }

    fn label(self) -> String {
        format!(
            "{} {} {}",
            self.day,
            MONTHS[usize::from(self.month - 1)],
            self.year
        )
    }
}

fn ticks(time: SYSTEMTIME) -> Option<u64> {
    let date = Date {
        year: time.wYear,
        month: time.wMonth,
        day: time.wDay,
    };
    if !(1601..=9999).contains(&date.year)
        || !(1..=12).contains(&date.month)
        || !(1..=date.days()).contains(&date.day)
        || time.wHour > 23
        || time.wMinute > 59
    {
        return None;
    }
    let before_year = |year: u64| year * 365 + year / 4 - year / 100 + year / 400;
    let days = before_year(u64::from(date.year) - 1) - before_year(1600)
        + (1..date.month)
            .map(|month| u64::from(Date { month, ..date }.days()))
            .sum::<u64>()
        + u64::from(date.day - 1);
    Some((days * 1440 + u64::from(time.wHour) * 60 + u64::from(time.wMinute)) * MINUTE)
}

fn parse_time(text: &str) -> Option<(u16, u16)> {
    let (h, m) = text.trim().split_once(':')?;
    let (h, m) = (h.parse().ok()?, m.parse().ok()?);
    (h < 24 && m < 60).then_some((h, m))
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Event {
    date: Date,
    title: String,
    time: String,
    reminder: usize,
    notified: bool,
}

impl Event {
    fn deadline(&self) -> Option<u64> {
        let minutes = REMINDERS.get(self.reminder)?.0?;
        let (h, m) = parse_time(&self.time)?;
        ticks(self.date.time(h, m))?.checked_sub(u64::from(minutes) * MINUTE)
    }
}

#[derive(Default)]
struct Draft {
    index: Option<usize>,
    title: String,
    time: String,
    reminder: usize,
    field: usize,
    edit: [search_edit::Edit; 2],
    error: &'static str,
}

impl Draft {
    fn new(event: Option<(usize, &Event)>) -> Self {
        let mut draft = if let Some((index, event)) = event {
            Self {
                index: Some(index),
                title: event.title.clone(),
                time: event.time.clone(),
                reminder: event.reminder.min(3),
                ..Self::default()
            }
        } else {
            Self {
                time: "09:00".into(),
                ..Self::default()
            }
        };
        draft.focus(0);
        draft
    }

    fn focus(&mut self, field: usize) {
        self.field = field;
        let value = if field == 0 { &self.title } else { &self.time };
        self.edit[field].select_all(value);
    }

    unsafe fn key(&mut self, hwnd: HWND, key: u16) {
        if key == VK_TAB {
            self.focus(1 - self.field);
            return;
        }
        let field = self.field;
        let text = if field == 0 {
            &mut self.title
        } else {
            &mut self.time
        };
        self.edit[field].key(text, hwnd, key, if field == 0 { 65 } else { 5 });
    }

    fn character(&mut self, key: usize) -> bool {
        let field = self.field;
        let text = if field == 0 {
            &mut self.title
        } else {
            &mut self.time
        };
        match key {
            8 => self.edit[field].delete(text, true),
            0x20..=0xffff => {
                self.edit[field].character(text, key as u16, if field == 0 { 65 } else { 5 })
            }
            _ => false,
        }
    }
}

pub struct Calendar {
    selected: Date,
    draft: Option<Draft>,
    offset: usize,
}

impl Default for Calendar {
    fn default() -> Self {
        Self {
            selected: Date::local().0,
            draft: None,
            offset: 0,
        }
    }
}

pub enum Action {
    Save(Vec<Event>),
    Weather,
}

impl Calendar {
    fn day_events(&self, events: &[Event]) -> Vec<usize> {
        let mut items: Vec<_> = events
            .iter()
            .enumerate()
            .filter_map(|(i, e)| (e.date == self.selected).then_some(i))
            .collect();
        items.sort_by_key(|&i| parse_time(&events[i].time));
        items
    }

    pub fn scroll(&mut self, x: f32, forward: bool, events: &[Event]) {
        if self.draft.is_some() {
            return;
        }
        if x < 355. {
            self.selected = self.selected.shift(if forward { 1 } else { -1 });
            self.offset = 0;
        } else if forward {
            self.offset = (self.offset + 1).min(self.day_events(events).len().saturating_sub(5));
        } else {
            self.offset = self.offset.saturating_sub(1);
        }
    }

    fn save(&mut self, events: &[Event]) -> Option<Action> {
        let draft = self.draft.as_mut()?;
        let title = draft.title.trim();
        let Some((hour, minute)) = parse_time(&draft.time) else {
            draft.error = "Saati 09:30 biçiminde gir.";
            return None;
        };
        if title.is_empty() {
            draft.error = "Bir etkinlik adı gir.";
            return None;
        }
        let mut events = events.to_vec();
        let event = Event {
            date: self.selected,
            title: title.into(),
            time: format!("{hour:02}:{minute:02}"),
            reminder: draft.reminder,
            notified: false,
        };
        if let Some(i) = draft.index {
            if let Some(previous) = events.get_mut(i) {
                *previous = event;
            }
        } else {
            events.push(event);
        }
        Some(Action::Save(events))
    }

    pub fn saved(&mut self) {
        self.draft = None;
        self.offset = 0;
    }

    pub fn failed(&mut self) {
        if let Some(draft) = &mut self.draft {
            draft.error = "Etkinlik kaydedilemedi.";
        }
    }

    pub fn back(&mut self) -> bool {
        self.draft.take().is_some()
    }

    pub unsafe fn key(&mut self, hwnd: HWND, key: u16, events: &[Event]) -> Option<Action> {
        if key == VK_RETURN && self.draft.is_some() {
            return self.save(events);
        }
        if let Some(draft) = &mut self.draft {
            draft.key(hwnd, key);
        }
        None
    }

    pub fn character(&mut self, key: usize) -> bool {
        self.draft
            .as_mut()
            .is_some_and(|draft| draft.character(key))
    }

    pub fn click(&mut self, x: f32, y: f32, events: &[Event]) -> Option<Action> {
        if let Some(draft) = &mut self.draft {
            match y {
                y if x >= 380. && (99. ..137.).contains(&y) => draft.focus(0),
                y if x >= 380. && (161. ..199.).contains(&y) => draft.focus(1),
                y if x >= 380. && (223. ..261.).contains(&y) => {
                    draft.reminder = (draft.reminder + 1) % REMINDERS.len()
                }
                y if (335. ..376.).contains(&y) && x >= 535. => return self.save(events),
                y if (335. ..376.).contains(&y) && (442. ..530.).contains(&x) => {
                    self.back();
                }
                y if (335. ..376.).contains(&y) && (380. ..440.).contains(&x) => {
                    if let Some(index) = draft.index {
                        let mut next = events.to_vec();
                        if index < next.len() {
                            next.remove(index);
                        }
                        return Some(Action::Save(next));
                    }
                }
                _ => {}
            }
            return None;
        }
        if (20. ..55.).contains(&y) {
            if (GRID_LEFT..GRID_LEFT + 35.).contains(&x) {
                self.scroll(0., false, events);
            }
            if (GRID_RIGHT - 35. ..GRID_RIGHT).contains(&x) {
                self.scroll(0., true, events);
            }
        } else if (DAYS_TOP..DAYS_TOP + 6. * WEEK_HEIGHT).contains(&y)
            && (GRID_LEFT..GRID_RIGHT).contains(&x)
        {
            let cell =
                ((x - GRID_LEFT) / DAY_WIDTH) as i32 + ((y - DAYS_TOP) / WEEK_HEIGHT) as i32 * 7;
            let day = cell - self.selected.offset() as i32 + 1;
            if (1..=i32::from(self.selected.days())).contains(&day) {
                self.selected.day = day as u16;
                self.offset = 0;
            }
        } else if (FOOTER_TOP..FOOTER_TOP + BUTTON_HEIGHT).contains(&y) {
            if (GRID_LEFT..GRID_LEFT + 84.).contains(&x) {
                *self = Self::default();
            }
            if (WEATHER_LEFT..GRID_RIGHT).contains(&x) {
                return Some(Action::Weather);
            }
            if (382. ..626.).contains(&x) {
                self.draft = Some(Draft::new(None));
            }
        } else if (101. ..341.).contains(&y) && (380. ..626.).contains(&x) {
            let row = ((y - 101.) / 48.) as usize;
            if let Some(&i) = self.day_events(events).get(self.offset + row) {
                self.draft = Some(Draft::new(Some((i, &events[i]))));
            }
        }
        None
    }

    pub unsafe fn draw(&self, c: &Canvas, bg: u32, accent: u32, events: &[Event]) {
        let fg = theme::foreground(bg);
        let soft = theme::muted(bg);
        c.rect(354., 19., 1., 375., 0., theme::alpha(fg, 29));
        let button = |text: &str, x: f32, y: f32, w: f32, primary: bool| {
            let fill = if primary {
                accent
            } else {
                theme::alpha(fg, 22)
            };
            c.rect(x, y, w, BUTTON_HEIGHT, 9., fill);
            c.centered_text_line(
                text,
                x,
                y + 7.,
                w,
                13.,
                if primary {
                    theme::foreground(accent)
                } else {
                    fg
                },
                true,
            );
        };
        button("‹", GRID_LEFT, 20., 35., false);
        button("›", GRID_RIGHT - 35., 20., 35., false);
        c.centered_text_line(
            &format!(
                "{} {}",
                MONTHS[usize::from(self.selected.month - 1)],
                self.selected.year
            ),
            GRID_LEFT + 35.,
            23.,
            GRID_RIGHT - GRID_LEFT - 70.,
            19.,
            fg,
            true,
        );
        for (i, label) in ["Pzt", "Sal", "Çar", "Per", "Cum", "Cmt", "Paz"]
            .into_iter()
            .enumerate()
        {
            c.centered_text_line(
                label,
                GRID_LEFT + i as f32 * DAY_WIDTH,
                71.,
                DAY_WIDTH,
                12.,
                soft,
                false,
            );
        }
        let today = Date::local().0;
        for day in 1..=self.selected.days() {
            let date = Date {
                day,
                ..self.selected
            };
            let i = self.selected.offset() + usize::from(day - 1);
            let x = GRID_LEFT + (i % 7) as f32 * DAY_WIDTH;
            let y = DAYS_TOP + (i / 7) as f32 * WEEK_HEIGHT;
            if date == self.selected {
                c.rect(x + 3., y, DAY_WIDTH - 6., 36., 10., accent);
            } else if date == today {
                c.focus_outline(x + 3., y, DAY_WIDTH - 6., 36., 10., accent);
            }
            let ink = if date == self.selected {
                theme::foreground(accent)
            } else {
                fg
            };
            c.centered_text_line(
                &day.to_string(),
                x,
                y + 7.,
                DAY_WIDTH,
                14.,
                ink,
                date == today,
            );
            if events.iter().any(|e| e.date == date) {
                c.circle(x + (DAY_WIDTH - 5.) / 2., y + 27., 5., ink);
            }
        }
        button("Bugün", GRID_LEFT, FOOTER_TOP, 84., false);
        button(
            "Hava durumu",
            WEATHER_LEFT,
            FOOTER_TOP,
            GRID_RIGHT - WEATHER_LEFT,
            false,
        );
        c.heavy_text_line(&self.selected.label(), 380., 23., 245., 18., fg, false);
        if let Some(draft) = &self.draft {
            for (i, (label, value, y)) in [
                ("Etkinlik adı", draft.title.as_str(), 99.),
                ("Saat", draft.time.as_str(), 161.),
                ("Hatırlatma", REMINDERS[draft.reminder].1, 223.),
            ]
            .into_iter()
            .enumerate()
            {
                c.text_line(label, 380., y - 20., 246., 12., soft, false);
                c.rect(380., y, 246., 38., 9., theme::alpha(fg, 21));
                if i == draft.field {
                    c.focus_outline(380., y, 246., 38., 9., accent);
                    draft.edit[i].paint(c, value, 392., y + 9., 218., fg, true);
                }
                c.text_line(value, 392., y + 8., 218., 14., fg, false);
                if i == 2 {
                    c.glyph("\u{E70D}", 600., y + 11., 13., soft);
                }
            }
            c.text_line(draft.error, 380., 282., 246., 12., fg, false);
            if draft.index.is_some() {
                button("Sil", 380., 335., 60., false);
            }
            button("Vazgeç", 444., 335., 86., false);
            button("Kaydet", 536., 335., 90., true);
        } else {
            let items = self.day_events(events);
            c.text_line(
                &format!("{} etkinlik", items.len()),
                380.,
                55.,
                246.,
                12.,
                soft,
                false,
            );
            if items.is_empty() {
                c.text_line(
                    "Bu gün için etkinlik yok.",
                    380.,
                    105.,
                    246.,
                    14.,
                    soft,
                    false,
                );
            }
            for (row, i) in items.into_iter().skip(self.offset).take(5).enumerate() {
                let event = &events[i];
                let y = 101. + row as f32 * 48.;
                c.rect(380., y, 246., 42., 9., theme::alpha(fg, 18));
                c.text_line(&event.time, 390., y + 10., 47., 13., soft, true);
                c.text_line(&event.title, 444., y + 8., 171., 14., fg, false);
            }
            button("+ Etkinlik ekle", 382., FOOTER_TOP, 244., true);
        }
    }
}

impl App {
    pub fn calendar_surface(&self, hwnd: HWND) -> Option<usize> {
        self.surfaces
            .iter()
            .position(|s| s.top == hwnd && s.expanded && s.notch_tab == Some(NotchView::Calendar))
    }

    pub unsafe fn calendar_key(&mut self, index: usize, key: u16, repeated: bool) {
        let surface = &mut self.surfaces[index];
        if key == VK_ESCAPE {
            if !repeated {
                if surface.calendar.back() {
                    self.draw_top(index);
                } else {
                    self.select_notch_tab(index, None);
                }
            }
        } else if key != VK_RETURN || !repeated {
            let action = surface
                .calendar
                .key(surface.top, key, &self.config.calendar_events);
            self.apply_calendar_action(index, action);
        }
    }

    pub unsafe fn apply_calendar_action(&mut self, index: usize, action: Option<Action>) {
        if matches!(action, Some(Action::Weather)) {
            self.surfaces[index].notch_switch_pressed = GetAsyncKeyState(VK_LBUTTON as i32) < 0;
            self.select_notch_tab(index, Some(NotchView::Weather));
            return;
        }
        if let Some(Action::Save(events)) = action {
            let mut config = self.config.clone();
            config.calendar_events = events;
            if config.save() {
                self.config = config;
                self.surfaces[index].calendar.saved();
            } else {
                self.surfaces[index].calendar.failed();
            }
        }
        self.draw_top(index);
    }

    pub unsafe fn calendar_reminders(&mut self) {
        let (_, now) = Date::local();
        if !self
            .config
            .calendar_events
            .iter()
            .any(|e| !e.notified && e.deadline().is_some_and(|at| at <= now))
        {
            return;
        }
        let mut config = self.config.clone();
        let mut notices = Vec::new();
        for event in &mut config.calendar_events {
            if !event.notified && event.deadline().is_some_and(|at| at <= now) {
                event.notified = true;
                if event
                    .deadline()
                    .is_some_and(|at| now - at <= 24 * 60 * MINUTE)
                {
                    notices.push(format!("{} · {}", event.time, event.title));
                }
            }
        }
        if !config.save() {
            return;
        }
        self.config = config;
        if !notices.is_empty() {
            let mut notice: NOTIFYICONDATAW = zeroed();
            notice.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
            notice.hWnd = self.controller;
            notice.uID = 1;
            notice.uFlags = NIF_INFO;
            notice.dwInfoFlags = NIIF_INFO;
            for (out, text) in [
                (&mut notice.szInfoTitle[..], "Umay Takvim"),
                (&mut notice.szInfo[..], notices.join("\n").as_str()),
            ] {
                let capacity = out.len() - 1;
                for (slot, unit) in out.iter_mut().take(capacity).zip(text.encode_utf16()) {
                    *slot = unit;
                }
            }
            self.calendar_notice = Shell_NotifyIconW(NIM_MODIFY, &notice) != 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expanded_grid_and_weather_footer_use_their_full_click_area() {
        let mut calendar = Calendar {
            selected: Date {
                year: 2026,
                month: 11,
                day: 26,
            },
            ..Calendar::default()
        };
        calendar.click(GRID_LEFT + 1., DAYS_TOP + WEEK_HEIGHT + 1., &[]);
        assert_eq!(calendar.selected.day, 2);
        calendar.click(GRID_RIGHT - 1., DAYS_TOP + WEEK_HEIGHT + 1., &[]);
        assert_eq!(calendar.selected.day, 8);
        assert!(matches!(
            calendar.click(WEATHER_LEFT + 1., FOOTER_TOP + BUTTON_HEIGHT - 1., &[]),
            Some(Action::Weather)
        ));
    }
    #[test]
    fn february_layout_and_reminder_crossing_midnight() {
        let date = Date {
            year: 2024,
            month: 2,
            day: 1,
        };
        assert_eq!(date.days(), 29);
        assert_eq!(date.offset(), 3);
        let event = Event {
            date,
            title: "Toplantı".into(),
            time: "00:05".into(),
            reminder: 2,
            notified: false,
        };
        assert_eq!(
            event.deadline(),
            ticks(
                Date {
                    year: 2024,
                    month: 1,
                    day: 31
                }
                .time(23, 50)
            )
        );
        assert_eq!(parse_time("25:00"), None);
    }
}
