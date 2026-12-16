//! The start banner: the palm logo in green and the name in white, written
//! on every server start. While first-run setup is open, the setup code
//! follows in a box. It goes to stderr, so the JSON log on stdout stays one
//! object per line.

use std::io::{self, Write};

use crate::features::setup::code::{SetupCode, SetupCodeOrigin};

/// The palm occupies the first `LOGO_COLUMNS` of every row; the name follows.
const LOGO_COLUMNS: usize = 27;

const ART: [&str; 14] = [
    "    ********",
    " **************",
    "****        ************",
    "**************************      *********                ***",
    "*****************      ****     ***    ****              ***",
    "    ****    ***************     ***     ***              ***",
    "   ***    **** ************     ***    ****   *******    ***  *** ****  ****   *** *****",
    "  ***   *****  ***              *********          ***   ***  **** ***** ****  *****",
    "  ************ ***              ***           ********   ***  ***   ***   ***  ****",
    "   ******  *** ****             ***          ***   ***   ***  ***   ***   ***  ***",
    "    ***    *** ****             ***          ***   ***   ***  ***   ***   ***  ***",
    "           *** ***              ***           ***** ***  ***  ***   ***   ***  ***",
    "          **** ***",
    "         *********",
];

/// Inner width of the setup code box, in characters.
const BOX_WIDTH: usize = 46;

const GREEN: &str = "\x1b[1;38;2;43;151;39m";
const WHITE: &str = "\x1b[1;97m";
const RESET: &str = "\x1b[0m";

#[derive(Clone, Copy)]
struct Paint(bool);

impl Paint {
    fn wrap(self, color: &str, text: &str) -> String {
        if self.0 && !text.trim().is_empty() {
            format!("{color}{text}{RESET}")
        } else {
            text.to_owned()
        }
    }
}

/// Writes the banner, and the setup code box while setup is open.
pub fn print(setup_code: Option<&SetupCode>) {
    let text = render(setup_code, true);
    let mut err = io::stderr().lock();
    // The banner is decoration: a closed stderr must never stop the server.
    let _ = err.write_all(text.as_bytes());
    let _ = err.flush();
}

fn render(setup_code: Option<&SetupCode>, color: bool) -> String {
    let paint = Paint(color);
    let mut out = String::from("\n");
    for row in ART {
        let split = row.len().min(LOGO_COLUMNS);
        let (palm, name) = row.split_at(split);
        out.push_str(&paint.wrap(GREEN, palm));
        out.push_str(&paint.wrap(WHITE, name));
        out.push('\n');
    }
    out.push('\n');
    if let Some(code) = setup_code {
        out.push_str(&setup_box(code, paint));
        out.push('\n');
    }
    out
}

fn setup_box(code: &SetupCode, paint: Paint) -> String {
    let lines: Vec<(String, bool)> = match code.origin() {
        SetupCodeOrigin::Generated => vec![
            ("SETUP CODE".to_owned(), false),
            (String::new(), false),
            (format!("    {}", code.display()), true),
            (String::new(), false),
            ("Enter this code in the setup wizard.".to_owned(), false),
            ("A new code is made on every restart".to_owned(), false),
            ("until setup is done.".to_owned(), false),
        ],
        SetupCodeOrigin::Operator => vec![
            ("SETUP CODE".to_owned(), false),
            (String::new(), false),
            ("Enter the code set in PALMYRA_SETUP_CODE".to_owned(), false),
            ("in the setup wizard.".to_owned(), false),
        ],
    };
    let border = "═".repeat(BOX_WIDTH + 2);
    let mut out = paint.wrap(GREEN, &format!("╔{border}╗"));
    out.push('\n');
    for (text, strong) in lines {
        let padding = " ".repeat(BOX_WIDTH.saturating_sub(text.chars().count()));
        let body = if strong {
            paint.wrap(WHITE, &text)
        } else {
            text
        };
        out.push_str(&paint.wrap(GREEN, "║ "));
        out.push_str(&body);
        out.push_str(&padding);
        out.push_str(&paint.wrap(GREEN, " ║"));
        out.push('\n');
    }
    out.push_str(&paint.wrap(GREEN, &format!("╚{border}╝")));
    out.push('\n');
    out
}

#[cfg(test)]
mod tests {
    use super::{render, ART, BOX_WIDTH, GREEN, LOGO_COLUMNS, WHITE};
    use crate::features::setup::code::SetupCode;

    #[test]
    fn unit_banner_without_setup_shows_only_the_logo() {
        let text = render(None, false);
        for row in ART {
            assert!(text.contains(row), "{row}");
        }
        assert!(!text.contains("SETUP CODE"));
        assert!(!text.contains('\x1b'));
    }

    #[test]
    fn unit_banner_box_carries_the_generated_code_in_even_rows() {
        let code = SetupCode::generate().unwrap();
        let text = render(Some(&code), false);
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
        let text = render(Some(&code), true);
        assert!(text.contains("PALMYRA_SETUP_CODE"));
        assert!(!text.to_lowercase().contains("operator-chosen-secret"));
        assert!(!text.contains(&code.display()));
    }

    #[test]
    fn unit_banner_paints_the_palm_green_and_the_name_white() {
        let text = render(None, true);
        assert!(text.contains(&format!("{GREEN}{}", &ART[3][..LOGO_COLUMNS])));
        assert!(text.contains(WHITE));
    }
}
