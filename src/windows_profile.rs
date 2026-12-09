//! Read-only Windows logon account information. Credentials and account
//! identifiers are never saved, and no Microsoft service is contacted.
use std::{os::windows::process::CommandExt, process::{Command, Stdio}, sync::mpsc};

#[derive(Clone, Debug)]
pub struct WindowsProfile {
    pub name: String,
    pub connected: bool,
    pub verified: bool,
}

impl WindowsProfile {
    pub fn guest() -> Self {
        Self {
            name: "Misafir".into(),
            connected: false,
            verified: false,
        }
    }

    pub fn subtitle(&self) -> &'static str {
        if self.connected {
            "Microsoft hesabı bağlı"
        } else if self.verified {
            "Yerel Windows hesabı"
        } else {
            "Hesap bilgisi kontrol ediliyor"
        }
    }

    pub fn short_status(&self) -> &'static str {
        if self.connected { "Microsoft hesabı" }
        else if self.verified { "Yerel hesap" }
        else { "Kontrol ediliyor" }
    }

    pub fn initial(&self) -> String {
        self.name.chars().next().unwrap_or('M').to_uppercase().collect()
    }
}

impl Default for WindowsProfile {
    fn default() -> Self { Self::guest() }
}

#[link(name = "secur32")]
extern "system" {
    fn GetUserNameExW(name_format: i32, buffer: *mut u16, size: *mut u32) -> u8;
}

fn extended_name(name_format: i32) -> Option<String> {
    let mut buffer = [0u16; 512];
    let mut len = buffer.len() as u32;
    let ok = unsafe { GetUserNameExW(name_format, buffer.as_mut_ptr(), &mut len) };
    if ok == 0 { return None; }
    let end = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
    (end > 0).then(|| String::from_utf16_lossy(&buffer[..end]))
}

fn safe_name(value: &str) -> Option<String> {
    let name=value.trim();
    if name.is_empty() || name.contains('@') || name.contains('\\') { return None; }
    let text:String=name.chars().filter(|c| !c.is_control()).take(60).collect();
    (!text.trim().is_empty()).then_some(text)
}

fn sam_username(sam: &str) -> String {
    let part=sam.rsplit('\\').next().unwrap_or(sam);
    safe_name(part).unwrap_or_else(||"Microsoft kullanıcısı".into())
}

// Uses the Windows account's PrincipalSource, not the SAM domain prefix.
// Microsoft sign-in often has MACHINE\username while PrincipalSource is
// MicrosoftAccount. An explicit match is required; local and unknown are not
// labeled as Microsoft. FullName may be blank on perfectly valid accounts.
fn classify(source: Option<&str>, sam: &str, full_name: Option<&str>) -> WindowsProfile {
    let source=source.unwrap_or("").trim();
    let verified=matches!(source,"MicrosoftAccount"|"Local"|"ActiveDirectory"|"AzureAD");
    let connected=source.eq_ignore_ascii_case("MicrosoftAccount");
    WindowsProfile {
        name:full_name.and_then(safe_name).unwrap_or_else(||sam_username(sam)),
        connected,
        verified,
    }
}

pub fn initial() -> WindowsProfile {
    let mut info=WindowsProfile::guest();
    if let Some(sam)=extended_name(2) {
        info.name=sam_username(&sam);
    }
    info
}

/// Starts a background PowerShell query once, without blocking Win-key
/// opening, hovering or mouse scrolling. PowerShell is Windows' documented
/// source for the current account's PrincipalSource, queried by the *current
/// token's SID*. Only two plain-text values are returned, never passwords or
/// access tokens. No argument incorporates usernames or other external data.
pub fn resolve_async() -> mpsc::Receiver<WindowsProfile> {
    let (sender,receiver)=mpsc::channel();
    std::thread::spawn(move || {
        let profile=resolve();
        let _=sender.send(profile);
    });
    receiver
}

fn resolve() -> WindowsProfile {
    let fallback=initial();
    let Some(sam)=extended_name(2) else {return fallback};
    if sam.split_once('\\').is_some_and(|(domain,_)|domain.eq_ignore_ascii_case("MicrosoftAccount")){
        return classify(Some("MicrosoftAccount"),&sam,extended_name(3).as_deref());
    }
    let powershell=std::env::var_os("SystemRoot")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(||std::path::PathBuf::from("C:\\Windows"))
        .join("System32\\WindowsPowerShell\\v1.0\\powershell.exe");
    // Windows PowerShell 5.1 has the Microsoft.PowerShell.LocalAccounts module
    // on 64-bit Windows. Its Get-LocalUser exposes PrincipalSource.
    const SCRIPT:&str=r#"
[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false)
try {
  $account = Get-LocalUser -SID ([System.Security.Principal.WindowsIdentity]::GetCurrent().User) -ErrorAction Stop
  [Console]::WriteLine([string]$account.PrincipalSource)
  [Console]::WriteLine(([string]$account.FullName) -replace '[\r\n]', ' ')
} catch {
  [Console]::WriteLine('Unknown')
  [Console]::WriteLine('')
}
"#;
    let result=Command::new(powershell)
        .args(["-NoLogo","-NoProfile","-NonInteractive","-Command",SCRIPT])
        .creation_flags(0x08000000) // CREATE_NO_WINDOW
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output();
    let Ok(output)=result else { return fallback };
    if !output.status.success() { return fallback; }
    let decoded=String::from_utf8_lossy(&output.stdout);
    let mut lines=decoded.lines();
    let source=lines.next().map(str::trim);
    let fullname=lines.next().map(str::trim);
    classify(source,&sam,fullname)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn microsoft_account_domain_is_not_required_when_principal_source_matches() {
        let p=classify(Some("MicrosoftAccount"),"MACHINE\\localname",Some("Örnek Kullanıcı"));
        assert!(p.connected && p.verified);
        assert_eq!(p.name,"Örnek Kullanıcı");
        assert!(!classify(Some("Local"),"MACHINE\\localname",Some("Local")).connected);
        assert!(!classify(None,"MACHINE\\localname",None).connected);
    }
    #[test]
    fn name_is_readable_and_email_is_not_displayed() {
        let p=classify(Some("MicrosoftAccount"),"MACHINE\\person",Some("person@example.com"));
        assert_eq!(p.name,"person");
        assert_eq!(p.initial(),"P");
        let p=classify(Some("Local"),"MACHINE\\localname",None);
        assert_eq!(p.subtitle(),"Yerel Windows hesabı");
    }
}
