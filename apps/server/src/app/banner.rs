//! The start banner: the logo, written on every server start. While
//! first-run setup is open, the setup code follows in a box. It is plain
//! text (no colour codes), so container panels show it as cleanly as a
//! terminal does. It goes to stderr, so the JSON log on stdout stays one
//! object per line.

use std::io::{self, Write};

use crate::features::setup::code::{SetupCode, SetupCodeOrigin};

const ART: [&str; 14] = [
    "    ********",
    " **************",
    "****        ************",
    "**************************      *********                ***",
    "*****************      ****     ***    ****              ***",
    "    ****    ***************     ***     ***              ***",
    "   ***    **** ************     ***    ****   *******    ***  *** ****  ****   ***   ***  *** *****  *******",
    "  ***   *****  ***              *********          ***   ***  **** ***** ****  ***   ***  *****           ***",
    "  ************ ***              ***           ********   ***  ***   ***   ***   *** ***   ****       ********",
    "   ******  *** ****             ***          ***   ***   ***  ***   ***   ***   *** ***   ***       ***   ***",
    "    ***    *** ****             ***          ***   ***   ***  ***   ***   ***    *****    ***       ***   ***",
    "           *** ***              ***           ***** ***  ***  ***   ***   ***     ***     ***        ***** ***",
    "          **** ***                                                               ***",
    "         *********                                                             ****",
];

/// Inner width of the setup code box, in characters.
const BOX_WIDTH: usize = 46;

/// Writes the banner, and the setup code box while setup is open.
pub fn print(setup_code: Option<&SetupCode>) {
    let text = render(setup_code);
    let mut err = io::stderr().lock();
    // The banner is decoration: a closed stderr must never stop the server.
    let _ = err.write_all(text.as_bytes());
    let _ = err.flush();
}

fn render(setup_code: Option<&SetupCode>) -> String {
    let mut out = String::from("\n");
    for row in ART {
        out.push_str(row);
        out.push('\n');
    }
    out.push('\n');
    if let Some(code) = setup_code {
        out.push_str(&setup_box(code));
        out.push('\n');
    }
    out
}

fn setup_box(code: &SetupCode) -> String {
    let lines: Vec<String> = match code.origin() {
        SetupCodeOrigin::Generated => vec![
            "SETUP CODE".to_owned(),
            String::new(),
            format!("    {}", code.display()),
            String::new(),
            "Enter this code in the setup wizard.".to_owned(),
            "A new code is made on every restart".to_owned(),
            "until setup is done.".to_owned(),
        ],
        SetupCodeOrigin::Operator => vec![
            "SETUP CODE".to_owned(),
            String::new(),
            "Enter the code set in PALMYRA_SETUP_CODE".to_owned(),
            "in the setup wizard.".to_owned(),
        ],
    };
    let border = "═".repeat(BOX_WIDTH + 2);
    let mut out = format!("╔{border}╗\n");
    for text in lines {
        let padding = " ".repeat(BOX_WIDTH.saturating_sub(text.chars().count()));
        out.push_str(&format!("║ {text}{padding} ║\n"));
    }
    out.push_str(&format!("╚{border}╝\n"));
    out
}

#[cfg(test)]
mod tests {
    use super::{render, ART, BOX_WIDTH};
    use crate::features::setup::code::SetupCode;

    #[test]
    fn unit_banner_without_setup_shows_only_the_logo() {
        let text = render(None);
        for row in ART {
            assert!(text.contains(row), "{row}");
        }
        assert!(!text.contains("SETUP CODE"));
    }

    #[test]
    fn unit_banner_box_carries_the_generated_code_in_even_rows() {
        let code = SetupCode::generate().unwrap();
        let text = render(Some(&code));
        assert!(text.contains("SETUP CODE"));
        assert!(text.contains(&code.display()));
        let rows: Vec<&str> = text
            .lines()
            .filter(|line| line.starts_with(['╔', '║', '╚']))
            .collect();
        assert_eq!(rows.len(), 9);
        for row in rows {
            assert_eq!(row.chars().count(), BOX_WIDTH + 4, "{row}");
        }
    }

    #[test]
    fn unit_banner_never_prints_an_operator_code() {
        let code = SetupCode::from_operator("operator-chosen-secret");
        let text = render(Some(&code));
        assert!(text.contains("PALMYRA_SETUP_CODE"));
        assert!(!text.to_lowercase().contains("operator-chosen-secret"));
        assert!(!text.contains(&code.display()));
    }

    #[test]
    fn unit_banner_is_plain_text_without_escape_codes() {
        let code = SetupCode::generate().unwrap();
        let text = render(Some(&code));
        assert!(!text.chars().any(|c| c.is_control() && c != '\n'));
    }
}
