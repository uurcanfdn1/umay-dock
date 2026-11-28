//! Search entry for the built-in screenshot tool.
use std::process::Command;

#[derive(Clone, Copy)]
pub enum App {
    Screenshot,
}

impl App {
    pub const ALL: [Self; 1] = [Self::Screenshot];

    pub fn name(self) -> &'static str {
        "Umay Ekran Alıntısı Aracı"
    }

    pub fn aliases(self) -> &'static str {
        "alıntı aracı|ekran görüntüsü|ekran alıntısı|winss|ss|screenshot|snipping tool"
    }

    pub fn glyph(self) -> &'static str {
        "\u{E722}"
    }

    pub fn launch(self) -> std::io::Result<()> {
        Command::new(std::env::current_exe()?).arg("--winss-settings").spawn()?;
        Ok(())
    }
}

#[cfg(test)]
#[test]
fn screenshot_search_accepts_turkish_and_short_aliases() {
    let app = App::Screenshot;
    for input in ["Alıntı aracı", "ekran görüntüsü", "SS", "WinSS"] {
        let query = crate::start_search::Query::new(input).unwrap();
        assert!(query.score(app.name(), app.aliases()).is_some(), "{input}");
    }
    let unrelated = crate::start_search::Query::new("hesap makinesi").unwrap();
    assert!(unrelated.score(app.name(), app.aliases()).is_none());
}
