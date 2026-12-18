use std::collections::BTreeMap;
use std::fmt;
use std::sync::OnceLock;

use minijinja::value::{Serde, Value};
use minijinja::{AutoEscape, Environment, Output, State, UndefinedBehavior};
use serde::Serialize;

use super::model::{DisplayText, FileNames, MailKind, MailParams, MAX_SUBJECT_CHARS};
use crate::domain::locale::LocaleCode;
use crate::infra::markup::write_escaped;

const FALLBACK_SUBJECT: &str = "Palmyra";

macro_rules! locale_sources {
    ($($code:literal),+ $(,)?) => {
        pub const LOCALE_SOURCES: &[(&str, &str)] = &[
            $((
                $code,
                include_str!(concat!(
                    "../../../../web/src/app/i18n/locales/",
                    $code,
                    "/emails.json"
                )),
            )),+
        ];
    };
}

locale_sources! {
    "ar-SA", "de-DE", "el-GR", "en-US", "es-ES", "fa-IR", "fr-FR", "he-IL", "hi-IN",
    "id-ID", "it-IT", "ja-JP", "ko-KR", "nl-NL", "pl-PL", "pt-BR", "ru-RU", "sv-SE",
    "th-TH", "tr-TR", "uk-UA", "vi-VN", "zh-CN",
}

const HTML_TEMPLATES: &[(&str, &str)] = &[
    (
        "layout.html.j2",
        include_str!("../../../templates/email/layout.html.j2"),
    ),
    (
        "password_reset.html.j2",
        include_str!("../../../templates/email/password_reset.html.j2"),
    ),
    (
        "email_verification.html.j2",
        include_str!("../../../templates/email/email_verification.html.j2"),
    ),
    (
        "invite.html.j2",
        include_str!("../../../templates/email/invite.html.j2"),
    ),
    (
        "share_recipient_notify.html.j2",
        include_str!("../../../templates/email/share_recipient_notify.html.j2"),
    ),
    (
        "reverse_share_owner_notify.html.j2",
        include_str!("../../../templates/email/reverse_share_owner_notify.html.j2"),
    ),
    (
        "security_notification.html.j2",
        include_str!("../../../templates/email/security_notification.html.j2"),
    ),
    (
        "reverse_share_invite.html.j2",
        include_str!("../../../templates/email/reverse_share_invite.html.j2"),
    ),
    (
        "share_owner_download_notify.html.j2",
        include_str!("../../../templates/email/share_owner_download_notify.html.j2"),
    ),
    (
        "smtp_test.html.j2",
        include_str!("../../../templates/email/smtp_test.html.j2"),
    ),
];

const TEXT_TEMPLATES: &[(&str, &str)] = &[
    (
        "password_reset.txt.j2",
        include_str!("../../../templates/email/password_reset.txt.j2"),
    ),
    (
        "email_verification.txt.j2",
        include_str!("../../../templates/email/email_verification.txt.j2"),
    ),
    (
        "invite.txt.j2",
        include_str!("../../../templates/email/invite.txt.j2"),
    ),
    (
        "share_recipient_notify.txt.j2",
        include_str!("../../../templates/email/share_recipient_notify.txt.j2"),
    ),
    (
        "reverse_share_owner_notify.txt.j2",
        include_str!("../../../templates/email/reverse_share_owner_notify.txt.j2"),
    ),
    (
        "security_notification.txt.j2",
        include_str!("../../../templates/email/security_notification.txt.j2"),
    ),
    (
        "reverse_share_invite.txt.j2",
        include_str!("../../../templates/email/reverse_share_invite.txt.j2"),
    ),
    (
        "share_owner_download_notify.txt.j2",
        include_str!("../../../templates/email/share_owner_download_notify.txt.j2"),
    ),
    (
        "smtp_test.txt.j2",
        include_str!("../../../templates/email/smtp_test.txt.j2"),
    ),
];

#[derive(Clone, Copy)]
pub struct RenderError;

impl RenderError {
    pub const fn code(self) -> &'static str {
        super::error::EMAIL_TEMPLATE_FAILED
    }
}

impl fmt::Display for RenderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the e-mail template could not be rendered")
    }
}

impl fmt::Debug for RenderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RenderError")
    }
}

impl std::error::Error for RenderError {}

impl From<minijinja::Error> for RenderError {
    fn from(_: minijinja::Error) -> Self {
        Self
    }
}

impl From<serde_json::Error> for RenderError {
    fn from(_: serde_json::Error) -> Self {
        Self
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct MailRenderer;

struct Inner {
    html: Environment<'static>,
    text: Environment<'static>,
}

static INNER: OnceLock<Result<Inner, RenderError>> = OnceLock::new();

impl MailRenderer {
    pub const fn new() -> Self {
        Self
    }

    fn inner(&self) -> Result<&'static Inner, RenderError> {
        match INNER.get_or_init(build) {
            Ok(inner) => Ok(inner),
            Err(error) => Err(*error),
        }
    }

    pub fn render(&self, request: &RenderRequest<'_>) -> Result<RenderedMail, RenderError> {
        let inner = self.inner()?;
        let context = Context::build(request);
        let kind = request.kind.as_str();
        let html = inner
            .html
            .get_template(&format!("{kind}.html.j2"))?
            .render(Serde(&context))?;
        let text = inner
            .text
            .get_template(&format!("{kind}.txt.j2"))?
            .render(Serde(&context))?;
        let subject = inner
            .text
            .get_template(&format!("frag.{}.{kind}.subject", request.locale.as_str()))?
            .render(Serde(&context))?;
        Ok(RenderedMail {
            subject: sanitize_subject(&subject),
            html,
            text,
        })
    }
}

impl MailRenderer {
    /// The SMTP test message: the shared layout with the settings it used.
    pub fn render_smtp_test(&self, mail: &SmtpTestMail<'_>) -> Result<RenderedMail, RenderError> {
        let inner = self.inner()?;
        let context = SmtpTestContext::build(mail);
        let html = inner
            .html
            .get_template("smtp_test.html.j2")?
            .render(Serde(&context))?;
        let text = inner
            .text
            .get_template("smtp_test.txt.j2")?
            .render(Serde(&context))?;
        let subject = inner
            .text
            .get_template(&format!("frag.{}.smtp_test.subject", mail.locale.as_str()))?
            .render(Serde(&context))?;
        Ok(RenderedMail {
            subject: sanitize_subject(&subject),
            html,
            text,
        })
    }
}

impl MailRenderer {
    /// The title and description of a public share's link card, from the
    /// `link_card.*` fragments of `locale`.
    pub fn render_link_card(
        &self,
        locale: LocaleCode,
        card: &LinkCardText<'_>,
    ) -> Result<LinkCardLines, RenderError> {
        let inner = self.inner()?;
        let line = |key: &str, context: &LinkCardContext| -> Result<String, RenderError> {
            Ok(inner
                .text
                .get_template(&fragment_name(locale.as_str(), &format!("link_card.{key}")))?
                .render(Serde(context))?)
        };
        match card {
            LinkCardText::Protected => {
                let context = LinkCardContext::default();
                Ok(LinkCardLines {
                    title: line("protected_title", &context)?,
                    description: line("protected_body", &context)?,
                })
            }
            LinkCardText::Open {
                name,
                file_count,
                size,
                expires_at,
                owner_name,
            } => {
                let context = LinkCardContext {
                    file_count: *file_count,
                    size: (*size).to_owned(),
                    expires_at: expires_at.map(expiry_text).unwrap_or_default(),
                    owner_name: owner_name
                        .map(|name| DisplayText::new(name).as_str().to_owned())
                        .unwrap_or_default(),
                };
                let title = match name {
                    Some(name) => DisplayText::new(name).as_str().to_owned(),
                    None => line("title", &context)?,
                };
                let mut parts = vec![line("files", &context)?, line("size", &context)?];
                if expires_at.is_some() {
                    parts.push(line("expires", &context)?);
                }
                if owner_name.is_some() {
                    parts.push(line("shared_by", &context)?);
                }
                Ok(LinkCardLines {
                    title,
                    description: parts.join(" \u{b7} "),
                })
            }
        }
    }
}

/// What a link card may say about a share. A password-protected share
/// says nothing about its files.
pub enum LinkCardText<'a> {
    Protected,
    Open {
        name: Option<&'a str>,
        file_count: u64,
        size: &'a str,
        /// Canonical UTC timestamp.
        expires_at: Option<&'a str>,
        owner_name: Option<&'a str>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkCardLines {
    pub title: String,
    pub description: String,
}

#[derive(Default, Serialize)]
struct LinkCardContext {
    file_count: u64,
    size: String,
    expires_at: String,
    owner_name: String,
}

/// What the SMTP test message reports. Never a password.
pub struct SmtpTestMail<'a> {
    pub locale: LocaleCode,
    pub app_name: &'a str,
    pub logo_url: Option<&'a str>,
    pub action_url: &'a str,
    pub host: &'a str,
    pub port: u16,
    /// `starttls`, `implicit` or `none`.
    pub security: &'a str,
    /// `None` when the server is used without signing in.
    pub username: Option<&'a str>,
    pub allow_self_signed_certificate: bool,
    pub sender: &'a str,
    pub recipient: &'a str,
    /// The values came from the form, not the saved settings.
    pub unsaved: bool,
    pub sent_at: &'a str,
}

#[derive(Serialize)]
struct DetailRow {
    /// The label fragment, `smtp_test.<label>`.
    label: &'static str,
    /// A value fragment, `smtp_test.<key>`, shown instead of `value`.
    key: Option<&'static str>,
    value: String,
}

impl DetailRow {
    fn text(label: &'static str, value: String) -> Self {
        Self {
            label,
            key: None,
            value,
        }
    }

    const fn word(label: &'static str, key: &'static str) -> Self {
        Self {
            label,
            key: Some(key),
            value: String::new(),
        }
    }
}

#[derive(Serialize)]
struct SmtpTestContext {
    locale: String,
    text_direction: &'static str,
    app_name: String,
    logo_url: Option<String>,
    recipient_name: String,
    action_url: String,
    details: Vec<DetailRow>,
}

impl SmtpTestContext {
    fn build(mail: &SmtpTestMail<'_>) -> Self {
        let security = match mail.security {
            "starttls" => DetailRow::text("security", "STARTTLS".to_owned()),
            "implicit" => DetailRow::text("security", "SSL/TLS".to_owned()),
            _ => DetailRow::word("security", "none"),
        };
        let mut details = vec![
            DetailRow::text("server", format!("{}:{}", mail.host, mail.port)),
            security,
        ];
        if mail.security != "none" {
            details.push(DetailRow::word(
                "certificate",
                if mail.allow_self_signed_certificate {
                    "cert_self_signed"
                } else {
                    "cert_verified"
                },
            ));
        }
        details.push(match mail.username {
            Some(user) => DetailRow::text("auth", user.to_owned()),
            None => DetailRow::word("auth", "none"),
        });
        details.extend([
            DetailRow::text("sender", mail.sender.to_owned()),
            DetailRow::text("recipient", mail.recipient.to_owned()),
            DetailRow::word("source", if mail.unsaved { "unsaved" } else { "saved" }),
            DetailRow::text("sent_at", mail.sent_at.to_owned()),
        ]);
        Self {
            locale: mail.locale.as_str().to_owned(),
            text_direction: text_direction(mail.locale),
            app_name: DisplayText::new(mail.app_name).as_str().to_owned(),
            logo_url: mail.logo_url.map(ToOwned::to_owned),
            recipient_name: String::new(),
            action_url: mail.action_url.to_owned(),
            details,
        }
    }
}

fn build() -> Result<Inner, RenderError> {
    Ok(Inner {
        html: environment(AutoEscape::Html, HTML_TEMPLATES)?,
        text: environment(AutoEscape::None, TEXT_TEMPLATES)?,
    })
}

pub struct RenderRequest<'a> {
    pub kind: MailKind,
    pub locale: LocaleCode,
    pub recipient_name: Option<&'a str>,
    pub app_name: &'a str,
    pub logo_url: Option<&'a str>,
    pub action_url: &'a str,
    pub params: &'a MailParams,
}

#[derive(Debug, Clone)]
pub struct RenderedMail {
    pub subject: String,
    pub html: String,
    pub text: String,
}

#[derive(Serialize)]
struct Context {
    locale: String,
    text_direction: &'static str,
    app_name: String,
    logo_url: Option<String>,
    recipient_name: String,
    action_url: String,
    expiry_minutes: u32,
    expiry_hours: u32,
    inviter_name: String,
    sender_name: String,
    share_name: String,
    file_names: String,
    file_count: usize,
    uploader_name: String,
    link_name: String,
    event: String,
    password_protected: bool,
    expires_at: String,
    downloads: String,
}

impl Context {
    fn build(request: &RenderRequest<'_>) -> Self {
        let mut context = Self {
            locale: request.locale.as_str().to_owned(),
            text_direction: text_direction(request.locale),
            app_name: DisplayText::new(request.app_name).as_str().to_owned(),
            logo_url: request.logo_url.map(ToOwned::to_owned),
            recipient_name: request
                .recipient_name
                .map(|name| DisplayText::new(name).as_str().to_owned())
                .unwrap_or_default(),
            action_url: request.action_url.to_owned(),
            expiry_minutes: 0,
            expiry_hours: 0,
            inviter_name: String::new(),
            sender_name: String::new(),
            share_name: String::new(),
            file_names: String::new(),
            file_count: 0,
            uploader_name: String::new(),
            link_name: String::new(),
            event: String::new(),
            password_protected: false,
            expires_at: String::new(),
            downloads: String::new(),
        };
        match request.params {
            MailParams::PasswordReset { expiry_minutes }
            | MailParams::EmailVerification { expiry_minutes } => {
                context.expiry_minutes = *expiry_minutes;
            }
            MailParams::Invite {
                inviter_name,
                expiry_hours,
            } => {
                context.inviter_name = defang(inviter_name.as_str());
                context.expiry_hours = *expiry_hours;
            }
            MailParams::ShareRecipientNotify {
                sender_name,
                share_name,
                file_names,
                password_protected,
                ..
            } => {
                context.sender_name = defang(sender_name.as_str());
                context.share_name = defang(share_name.as_str());
                context.file_names = quoted_names(file_names);
                context.file_count = file_names.len();
                context.password_protected = *password_protected;
            }
            MailParams::ReverseShareInvite {
                sender_name,
                link_name,
                password_protected,
                expires_at,
                ..
            } => {
                context.sender_name = defang(sender_name.as_str());
                context.link_name = defang(link_name.as_str());
                context.password_protected = *password_protected;
                context.expires_at = expires_at
                    .as_ref()
                    .map(|at| expiry_text(at.as_str()))
                    .unwrap_or_default();
            }
            MailParams::ReverseShareOwnerNotify {
                uploader_name,
                link_name,
                file_names,
            } => {
                context.uploader_name = defang(uploader_name.as_str());
                context.link_name = defang(link_name.as_str());
                context.file_names = quoted_names(file_names);
                context.file_count = file_names.len();
            }
            MailParams::ShareOwnerDownloadNotify {
                link_name,
                file_names,
                downloads,
            } => {
                context.link_name = defang(link_name.as_str());
                context.file_names = quoted_names(file_names);
                context.file_count = file_names.len();
                context.downloads = downloads.as_str().to_owned();
            }
            MailParams::SecurityNotification { event } => {
                context.event = event.as_str().to_owned();
            }
        }
        context
    }
}

/// File names as the sender wrote them, each quoted, disarmed and on a line
/// of its own below the label.
fn quoted_names(names: &FileNames) -> String {
    names
        .iter()
        .map(|name| format!("\n\u{201c}{}\u{201d}", defang(name)))
        .collect()
}

/// Common file extensions that are not top-level domains: a name ending in
/// one cannot be a host name, so `plan.pdf` stays as written. Extensions
/// that are also domains (`.zip`, `.mov`, `.app`, ...) are not listed.
const FILE_EXTENSIONS: &[&str] = &[
    "aif", "aiff", "avi", "bat", "bmp", "conf", "cfg", "csv", "css", "db", "deb", "dmg", "doc",
    "docm", "docx", "dot", "dotx", "dwg", "dxf", "eml", "epub", "eps", "exe", "flac", "flv", "gif",
    "gz", "heic", "heif", "htm", "html", "ico", "ics", "indd", "ini", "iso", "jar", "java", "jpeg",
    "jpg", "js", "json", "jsx", "key", "log", "m", "markdown", "mkv", "mpeg", "mpg", "msg", "msi",
    "numbers", "odg", "odp", "ods", "odt", "ogg", "opus", "otf", "pdf", "php", "png", "pps",
    "ppsx", "ppt", "pptm", "pptx", "psd", "rar", "raw", "rpm", "rtf", "sql", "sqlite", "svg",
    "tar", "tex", "tgz", "tif", "tiff", "toml", "tsv", "ttf", "txt", "vcf", "wav", "webm", "webp",
    "wma", "wmv", "woff", "xls", "xlsb", "xlsm", "xlsx", "xml", "xz", "yaml", "yml",
];

fn is_dot(c: char) -> bool {
    matches!(c, '.' | '\u{3002}' | '\u{ff0e}' | '\u{ff61}')
}

/// The zero-width non-joiner: not shown, and it ends an address.
const LINK_BREAK: char = '\u{200c}';

/// Disarms text a user wrote (names of people, links and files) before it
/// goes into a mail, so mail clients do not turn it into a link: an invisible
/// [`LINK_BREAK`] follows the colon of a scheme and the dots of anything that
/// reads as a host name. Other text, such as `plan.pdf`, is left as written.
pub fn defang(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    for piece in text.split_inclusive(char::is_whitespace) {
        let token = piece.trim_end_matches(char::is_whitespace);
        let space = &piece[token.len()..];
        if looks_linkable(token) {
            for c in token.chars() {
                out.push(c);
                if is_dot(c) || c == ':' {
                    out.push(LINK_BREAK);
                }
            }
        } else {
            out.push_str(token);
        }
        out.push_str(space);
    }
    out
}

fn looks_linkable(token: &str) -> bool {
    let lower = token.to_lowercase();
    if lower.contains("://") || lower.contains("www.") {
        return true;
    }
    let after_user = lower.rsplit('@').next().unwrap_or(&lower);
    let host = after_user
        .trim_start_matches(|c: char| !c.is_alphanumeric())
        .split(['/', '?', '#', ':', '\\'])
        .next()
        .unwrap_or_default()
        .trim_end_matches(|c: char| !c.is_alphanumeric());
    let labels: Vec<&str> = host.split(is_dot).collect();
    let Some(last) = labels.last() else {
        return false;
    };
    labels.len() >= 2
        && labels.iter().all(|label| !label.is_empty())
        && last.chars().count() >= 2
        && last.chars().all(char::is_alphabetic)
        && !FILE_EXTENSIONS.contains(last)
}

fn environment(
    auto_escape: AutoEscape,
    templates: &'static [(&'static str, &'static str)],
) -> Result<Environment<'static>, RenderError> {
    let plain = matches!(auto_escape, AutoEscape::None);
    let mut environment = Environment::empty();
    environment.set_undefined_behavior(UndefinedBehavior::Strict);
    environment.set_auto_escape_callback(move |_| auto_escape.clone());
    if !plain {
        environment.set_formatter(format_html);
    }
    for (name, source) in templates {
        environment.add_template_owned(*name, *source)?;
    }
    for (locale, json) in LOCALE_SOURCES {
        let fragments: BTreeMap<String, String> = serde_json::from_str(json)?;
        // In right-to-left locales every value keeps its own direction, so a
        // Latin file name, link name or person's name with brackets or
        // punctuation does not reorder inside the sentence. Plain-text parts
        // and subjects have no markup to carry direction: each value is
        // isolated with FSI…PDI. HTML parts wrap each value in <bdi>; the value
        // itself is still escaped by the HTML auto-escape. The HTML <title> is
        // plain text where a tag would show literally, so subject fragments
        // stay as written there.
        let rtl = locale
            .parse::<LocaleCode>()
            .is_ok_and(|code| text_direction(code) == "rtl");
        for (key, source) in fragments {
            let source = if !rtl {
                source
            } else if plain {
                isolate_placeholders(&source)
            } else if key.ends_with(".subject") {
                source
            } else {
                bdi_placeholders(&source)
            };
            environment.add_template_owned(fragment_name(locale, &key), source)?;
        }
    }
    Ok(environment)
}

/// Values in HTML parts: escaped, with a line break for every new line.
fn format_html(
    out: &mut Output<'_>,
    state: &mut State<'_, '_>,
    value: &Value,
) -> Result<(), minijinja::Error> {
    let Some(text) = value.as_str() else {
        return minijinja::escape_formatter(out, state, value);
    };
    for (index, line) in text.split('\n').enumerate() {
        if index > 0 {
            out.write_str("<br>")?;
        }
        write_escaped(out, line)?;
    }
    Ok(())
}

fn isolate_placeholders(source: &str) -> String {
    source
        .replace("{{", "\u{2068}{{")
        .replace("}}", "}}\u{2069}")
}

fn bdi_placeholders(source: &str) -> String {
    source.replace("{{", "<bdi>{{").replace("}}", "}}</bdi>")
}

/// `2026-12-31T12:00:00.000Z` reads as `2026-12-31 12:00 UTC`; anything
/// else is shown as stored.
fn expiry_text(canonical: &str) -> String {
    match canonical.get(..16) {
        Some(minutes) if canonical.len() == 24 && canonical.ends_with('Z') => {
            format!("{} UTC", minutes.replacen('T', " ", 1))
        }
        _ => canonical.to_owned(),
    }
}

fn fragment_name(locale: &str, key: &str) -> String {
    format!("frag.{locale}.{key}")
}

fn text_direction(locale: LocaleCode) -> &'static str {
    match locale {
        LocaleCode::ArSa | LocaleCode::FaIr | LocaleCode::HeIl => "rtl",
        _ => "ltr",
    }
}

pub fn sanitize_subject(raw: &str) -> String {
    let mut cleaned = String::with_capacity(raw.len().min(MAX_SUBJECT_CHARS));
    let mut count = 0;
    for ch in raw.chars() {
        if ch.is_control() {
            continue;
        }
        if count == MAX_SUBJECT_CHARS {
            break;
        }
        cleaned.push(ch);
        count += 1;
    }
    let cleaned = cleaned.trim();
    if cleaned.is_empty() {
        FALLBACK_SUBJECT.to_owned()
    } else {
        cleaned.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use tl::{Node, ParserOptions};

    use super::*;
    use crate::features::email::model::{FileNames, SecurityEvent};

    const BASE: &str = "https://palmyra.example";
    const HOSTILE_IMG: &str = "<img src=x onerror=alert(1)>";
    const HOSTILE_TD: &str = "</td><script>alert(2)</script>";
    const HOSTILE_JS: &str = "<a href=\"javascript:alert(3)\">x</a>";
    const HOSTILE_AMP: &str = "& unpaired <";
    const HOSTILE_RTL: &str = "name\u{202e}evil";

    fn params_for(kind: MailKind) -> MailParams {
        params_from(
            kind,
            [
                HOSTILE_IMG,
                HOSTILE_TD,
                HOSTILE_JS,
                HOSTILE_AMP,
                HOSTILE_RTL,
            ],
        )
    }

    /// The same mail with harmless text: the markup every mail of `kind` has.
    fn plain_params_for(kind: MailKind) -> MailParams {
        params_from(kind, ["Ada", "Q3 report", "Grace", "Tax forms", "notes"])
    }

    fn params_from(kind: MailKind, text: [&str; 5]) -> MailParams {
        let [img, td, js, amp, rtl] = text;
        let names = FileNames::new([td, img, amp, rtl]);
        match kind {
            MailKind::PasswordReset => MailParams::PasswordReset { expiry_minutes: 60 },
            MailKind::EmailVerification => MailParams::EmailVerification { expiry_minutes: 60 },
            MailKind::Invite => MailParams::Invite {
                inviter_name: DisplayText::new(img),
                expiry_hours: 24,
            },
            MailKind::ShareRecipientNotify => MailParams::ShareRecipientNotify {
                sender_name: DisplayText::new(img),
                share_name: DisplayText::new(td),
                share_alias: DisplayText::new("abc123"),
                file_names: names,
                password_protected: true,
            },
            MailKind::ReverseShareOwnerNotify => MailParams::ReverseShareOwnerNotify {
                uploader_name: DisplayText::new(js),
                link_name: DisplayText::new(amp),
                file_names: names,
            },
            MailKind::SecurityNotification => MailParams::SecurityNotification {
                event: SecurityEvent::PasswordChanged,
            },
            MailKind::ReverseShareInvite => MailParams::ReverseShareInvite {
                sender_name: DisplayText::new(img),
                link_name: DisplayText::new(td),
                link_alias: DisplayText::new("abc123"),
                password_protected: true,
                expires_at: Some(DisplayText::new("2026-12-31T12:00:00.000Z")),
            },
            MailKind::ShareOwnerDownloadNotify => MailParams::ShareOwnerDownloadNotify {
                link_name: DisplayText::new(amp),
                file_names: names,
                downloads: DisplayText::new("2 / 10"),
            },
        }
    }

    fn render_with(
        renderer: &MailRenderer,
        kind: MailKind,
        locale: LocaleCode,
        app_name: &str,
    ) -> RenderedMail {
        render_params(
            renderer,
            kind,
            locale,
            app_name,
            &params_for(kind),
            HOSTILE_TD,
        )
    }

    fn render_plain(renderer: &MailRenderer, kind: MailKind, locale: LocaleCode) -> RenderedMail {
        render_params(
            renderer,
            kind,
            locale,
            "Palmyra",
            &plain_params_for(kind),
            "Ada",
        )
    }

    fn render_params(
        renderer: &MailRenderer,
        kind: MailKind,
        locale: LocaleCode,
        app_name: &str,
        params: &MailParams,
        recipient_name: &str,
    ) -> RenderedMail {
        let action_url = format!("{BASE}/s/abc123");
        let request = RenderRequest {
            kind,
            locale,
            recipient_name: Some(recipient_name),
            app_name,
            logo_url: None,
            action_url: &action_url,
            params,
        };
        renderer.render(&request).unwrap()
    }

    fn tags(html: &str) -> Vec<String> {
        let dom = tl::parse(html, ParserOptions::default()).unwrap();
        dom.nodes()
            .iter()
            .filter_map(Node::as_tag)
            .map(|tag| tag.name().as_utf8_str().to_ascii_lowercase())
            .collect()
    }

    fn anchors(html: &str) -> Vec<String> {
        let dom = tl::parse(html, ParserOptions::default()).unwrap();
        dom.nodes()
            .iter()
            .filter_map(Node::as_tag)
            .filter(|tag| tag.name().as_utf8_str().eq_ignore_ascii_case("a"))
            .filter_map(|tag| {
                tag.attributes()
                    .get("href")
                    .flatten()
                    .map(|href| decode_entities(&href.as_utf8_str()))
            })
            .collect()
    }

    fn decode_entities(text: &str) -> String {
        text.replace("&quot;", "\"")
            .replace("&#x27;", "'")
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&amp;", "&")
    }

    #[test]
    #[expect(
        non_snake_case,
        reason = "regression test names keep the upper-case catalogue identifier"
    )]
    fn regression_R046_email_template_html_escaping() {
        let renderer = MailRenderer::new();
        let ten_k = format!("{}<script>alert(9)</script>", "A".repeat(10_000));

        for kind in MailKind::ALL {
            for locale in LocaleCode::ALL {
                let rendered = render_with(&renderer, kind, *locale, HOSTILE_IMG);

                assert!(!rendered.subject.contains('\r'), "{kind} {locale}");
                assert!(!rendered.subject.contains('\n'), "{kind} {locale}");
                assert!(rendered.subject.chars().count() <= MAX_SUBJECT_CHARS);
                assert!(!rendered.subject.is_empty());

                assert!(rendered.text.contains(BASE));
                assert!(!rendered.text.is_empty());

                // The layout draws its own tables; hostile text adds no
                // element at all: the markup equals that of harmless text.
                let parsed = tags(&rendered.html);
                for forbidden in ["script", "img", "iframe", "object", "embed", "form"] {
                    assert!(
                        !parsed.iter().any(|tag| tag == forbidden),
                        "{forbidden} element rendered for {kind} in {locale}"
                    );
                }
                let plain = render_plain(&renderer, kind, *locale);
                assert_eq!(parsed, tags(&plain.html), "{kind} in {locale}");

                // The button and the copy-paste line: both the server's link.
                let links = anchors(&rendered.html);
                assert_eq!(
                    links,
                    vec![format!("{BASE}/s/abc123"); 2],
                    "server-derived link expected for {kind} in {locale}"
                );

                assert!(rendered.html.contains("&lt;img"), "{kind} in {locale}");
                assert!(!rendered.html.contains(HOSTILE_IMG), "{kind} in {locale}");

                let bounded = render_with(&renderer, kind, *locale, &ten_k);
                assert!(!bounded.html.contains(&ten_k), "{kind} in {locale}");
                assert!(
                    bounded.html.contains(&"A".repeat(MAX_SUBJECT_CHARS)),
                    "{kind} in {locale}"
                );
                assert!(!bounded.subject.contains('\n'));
                let bounded_tags = tags(&bounded.html);
                assert!(!bounded_tags.iter().any(|tag| tag == "script"));

                let crlf = render_with(
                    &renderer,
                    kind,
                    *locale,
                    "Header\r\nBcc: injected@example.test",
                );
                assert!(!crlf.subject.contains('\r'), "{kind} in {locale}");
                assert!(!crlf.subject.contains('\n'), "{kind} in {locale}");
                assert!(crlf.subject.chars().count() <= MAX_SUBJECT_CHARS);
            }
        }
    }

    #[test]
    fn unit_sanitize_subject_strips_crlf_and_bounds() {
        assert_eq!(
            sanitize_subject("ok\r\nBcc: evil@example.test"),
            "okBcc: evil@example.test"
        );
        assert!(!sanitize_subject("x\r\ny").contains('\n'));
        assert!(!sanitize_subject("x\u{0}y").contains('\u{0}'));
        assert_eq!(sanitize_subject("   "), FALLBACK_SUBJECT);
        assert_eq!(sanitize_subject(""), FALLBACK_SUBJECT);
        let long = "s".repeat(10_000);
        assert_eq!(sanitize_subject(&long).chars().count(), MAX_SUBJECT_CHARS);
    }

    #[test]
    fn unit_email_locale_key_parity() {
        let mut expected: Option<BTreeSet<String>> = None;
        for (locale, json) in LOCALE_SOURCES {
            let fragments: BTreeMap<String, String> = serde_json::from_str(json).unwrap();
            assert!(!fragments.is_empty(), "{locale}");
            assert!(
                fragments.keys().all(|key| !key.is_empty()),
                "{locale} has an empty key"
            );
            let keys: BTreeSet<String> = fragments.keys().cloned().collect();
            match &expected {
                None => expected = Some(keys),
                Some(expected) => assert_eq!(&keys, expected, "{locale} key set differs"),
            }
        }
        assert_eq!(LOCALE_SOURCES.len(), 23);
        assert_eq!(LocaleCode::ALL.len(), 23);
        let expected = expected.unwrap();
        assert!(expected.contains("password_reset.subject"));
        assert!(expected.contains("security_notification.event.password_changed"));
    }

    fn locale_json(locale: &str) -> &'static str {
        LOCALE_SOURCES
            .iter()
            .find(|(code, _)| *code == locale)
            .map(|(_, json)| *json)
            .unwrap()
    }

    fn placeholders(value: &str) -> BTreeSet<String> {
        let mut found = BTreeSet::new();
        let mut rest = value;
        while let Some(start) = rest.find("{{") {
            let after = &rest[start + 2..];
            let Some(end) = after.find("}}") else {
                break;
            };
            found.insert(after[..end].trim().to_owned());
            rest = &after[end + 2..];
        }
        found
    }

    fn without_placeholders(value: &str) -> String {
        let mut plain = String::new();
        let mut rest = value;
        while let Some(start) = rest.find("{{") {
            plain.push_str(&rest[..start]);
            let after = &rest[start + 2..];
            let Some(end) = after.find("}}") else {
                plain.push_str(&rest[start..]);
                return plain;
            };
            rest = &after[end + 2..];
        }
        plain.push_str(rest);
        plain
    }

    #[test]
    fn unit_email_locale_translations_are_localised() {
        let source = locale_json("en-US");
        let base: BTreeMap<String, String> = serde_json::from_str(source).unwrap();
        for (locale, json) in LOCALE_SOURCES {
            let fragments: BTreeMap<String, String> = serde_json::from_str(json).unwrap();
            let mut differing = 0;
            for (key, value) in &fragments {
                let base_value = &base[key];
                assert_eq!(
                    placeholders(value),
                    placeholders(base_value),
                    "{locale}:{key} placeholder set differs"
                );
                let plain = without_placeholders(value);
                for forbidden in ['<', '>', '&', '{', '}'] {
                    assert!(
                        !plain.contains(forbidden),
                        "{locale}:{key} contains raw {forbidden:?}"
                    );
                }
                assert!(
                    !value.contains('\r') && !value.contains('\n'),
                    "{locale}:{key} contains a line break"
                );
                if value != base_value {
                    differing += 1;
                }
            }
            if *locale == "en-US" {
                assert_eq!(differing, 0, "en-US is the canonical source locale");
            } else {
                assert_ne!(*json, source, "{locale} must not reuse the en-US file");
                assert!(
                    differing >= 20,
                    "{locale} only differs from en-US in {differing} of {} keys",
                    base.len()
                );
            }
        }
    }

    #[test]
    fn unit_every_kind_and_locale_renders() {
        let renderer = MailRenderer::new();
        let logo_url = format!("{BASE}/logo.webp");
        let action_url = format!("{BASE}/x");
        for kind in MailKind::ALL {
            for locale in LocaleCode::ALL {
                let params = params_for(kind);
                let request = RenderRequest {
                    kind,
                    locale: *locale,
                    recipient_name: Some("Ada"),
                    app_name: "Palmyra",
                    logo_url: Some(&logo_url),
                    action_url: &action_url,
                    params: &params,
                };
                let rendered = renderer.render(&request).unwrap();
                assert!(!rendered.subject.is_empty());
                assert!(rendered.html.contains("<!doctype html>"));
                assert!(rendered.html.contains("logo.webp"));
                assert!(rendered.html.contains("alt=\"Palmyra\""));
                assert!(!rendered.text.is_empty());
            }
        }
    }

    fn smtp_test_mail(locale: LocaleCode, username: Option<&str>) -> RenderedMail {
        MailRenderer::new()
            .render_smtp_test(&SmtpTestMail {
                locale,
                app_name: "Palmyra",
                logo_url: Some("cid:brand-logo"),
                action_url: "https://palmyra.example/admin/smtp",
                host: "mail.example.test",
                port: 587,
                security: "starttls",
                username,
                allow_self_signed_certificate: false,
                sender: "Palmyra <palmyra@example.test>",
                recipient: "ada@example.test",
                unsaved: true,
                sent_at: "2026-12-17 10:42:05 UTC",
            })
            .unwrap()
    }

    #[test]
    fn unit_smtp_test_mail_renders_in_every_locale_with_its_settings() {
        for locale in LocaleCode::ALL {
            let mail = smtp_test_mail(*locale, Some("mailer"));
            assert!(!mail.subject.is_empty(), "{locale:?}");
            assert!(mail.html.contains("<!doctype html>"), "{locale:?}");
            assert!(mail.html.contains("cid:brand-logo"), "{locale:?}");
            for part in [&mail.html, &mail.text] {
                assert!(part.contains("mail.example.test:587"), "{locale:?}");
                assert!(part.contains("STARTTLS"), "{locale:?}");
                assert!(part.contains("mailer"), "{locale:?}");
                assert!(part.contains("ada@example.test"), "{locale:?}");
                assert!(part.contains("2026-12-17 10:42:05 UTC"), "{locale:?}");
            }
            assert!(
                mail.text.contains("https://palmyra.example/admin/smtp"),
                "{locale:?}"
            );
            assert!(
                anchors(&mail.html).contains(&"https://palmyra.example/admin/smtp".to_owned()),
                "{locale:?}"
            );
        }
        let en = smtp_test_mail(LocaleCode::EnUs, None);
        assert_eq!(en.subject, "Palmyra SMTP test");
        assert!(en.text.contains("Sign-in: None"), "{}", en.text);
        assert!(en.html.contains("&lt;palmyra@example.test&gt;"));
    }

    fn link_mail(params: MailParams, locale: LocaleCode) -> RenderedMail {
        let action_url = format!("{BASE}/r/tax-2026");
        MailRenderer::new()
            .render(&RenderRequest {
                kind: params.kind(),
                locale,
                recipient_name: None,
                app_name: "Palmyra",
                logo_url: None,
                action_url: &action_url,
                params: &params,
            })
            .unwrap()
    }

    #[test]
    fn unit_link_mails_name_the_password_requirement_only_when_set() {
        let share = |password_protected| MailParams::ShareRecipientNotify {
            sender_name: DisplayText::new("Ada Lovelace"),
            share_name: DisplayText::new("Q4"),
            share_alias: DisplayText::new("abc123"),
            file_names: FileNames::new(["plan.pdf"]),
            password_protected,
        };
        let invite =
            |password_protected, expires_at: Option<&str>| MailParams::ReverseShareInvite {
                sender_name: DisplayText::new("Ada Lovelace"),
                link_name: DisplayText::new("Tax forms"),
                link_alias: DisplayText::new("tax-2026"),
                password_protected,
                expires_at: expires_at.map(DisplayText::new),
            };
        let en = locale_json("en-US");
        let fragments: BTreeMap<String, String> = serde_json::from_str(en).unwrap();
        let share_line = &fragments["share_recipient_notify.password"];
        let invite_line = &fragments["reverse_share_invite.password"];

        let protected = link_mail(share(true), LocaleCode::EnUs);
        assert!(
            protected.text.contains(share_line.as_str()),
            "{}",
            protected.text
        );
        assert!(
            protected.html.contains("Ask the sender"),
            "{}",
            protected.html
        );
        let open = link_mail(share(false), LocaleCode::EnUs);
        assert!(!open.text.contains(share_line.as_str()));

        let protected = link_mail(
            invite(true, Some("2026-12-31T12:00:00.000Z")),
            LocaleCode::EnUs,
        );
        assert!(
            protected.text.contains(invite_line.as_str()),
            "{}",
            protected.text
        );
        assert!(protected.text.contains("Ada Lovelace"));
        assert!(protected.text.contains("Tax forms"));
        assert!(protected.text.contains("2026-12-31 12:00 UTC"));
        assert!(protected.text.contains(&format!("{BASE}/r/tax-2026")));
        assert!(protected.subject.contains("Ada Lovelace"));
        let open = link_mail(invite(false, None), LocaleCode::EnUs);
        assert!(!open.text.contains(invite_line.as_str()));
        assert!(!open.text.contains("UTC"));

        let turkish = link_mail(invite(true, None), LocaleCode::TrTr);
        assert!(turkish.text.contains("Ada Lovelace"));
        assert!(!turkish.text.contains(invite_line.as_str()));
    }

    #[test]
    fn unit_defang_disarms_links_and_keeps_plain_names() {
        for (input, expected) in [
            (
                "https://evil.example/login",
                "https:\u{200c}//evil.\u{200c}example/login",
            ),
            (
                "see www.evil.example now",
                "see www.\u{200c}evil.\u{200c}example now",
            ),
            ("evil.example", "evil.\u{200c}example"),
            ("(evil.example)", "(evil.\u{200c}example)"),
            ("ada@evil.example", "ada@evil.\u{200c}example"),
            ("EVIL.EXAMPLE:8080/x", "EVIL.\u{200c}EXAMPLE:\u{200c}8080/x"),
            ("evil\u{3002}example", "evil\u{3002}\u{200c}example"),
            (
                "ftp://10.0.0.1/a",
                "ftp:\u{200c}//10.\u{200c}0.\u{200c}0.\u{200c}1/a",
            ),
            ("plan.pdf", "plan.pdf"),
            ("archive.tar.gz", "archive.tar.gz"),
            ("photo 2026.jpg", "photo 2026.jpg"),
            ("backup.zip", "backup.\u{200c}zip"),
            ("Ada Lovelace", "Ada Lovelace"),
            ("v1.2", "v1.2"),
            ("J.R.R. Tolkien", "J.R.R. Tolkien"),
            ("", ""),
        ] {
            assert_eq!(defang(input), expected, "{input:?}");
        }
    }

    #[test]
    fn unit_link_mails_disarm_sender_text_in_html_and_text() {
        let share = MailParams::ShareRecipientNotify {
            sender_name: DisplayText::new("Support www.evil.example"),
            share_name: DisplayText::new("Reset at https://evil.example/reset"),
            share_alias: DisplayText::new("abc123"),
            file_names: FileNames::new(["login.evil.example", "plan.pdf"]),
            password_protected: false,
        };
        let invite = MailParams::ReverseShareInvite {
            sender_name: DisplayText::new("evil.example"),
            link_name: DisplayText::new("Visit http://evil.example"),
            link_alias: DisplayText::new("tax-2026"),
            password_protected: false,
            expires_at: None,
        };
        let owner = MailParams::ReverseShareOwnerNotify {
            uploader_name: DisplayText::new("www.evil.example"),
            link_name: DisplayText::new("evil.example"),
            file_names: FileNames::new(["https://evil.example"]),
        };
        for params in [share, invite, owner] {
            let rendered = link_mail(params, LocaleCode::EnUs);
            for body in [&rendered.html, &rendered.text, &rendered.subject] {
                assert!(!body.contains("evil.example"), "{body}");
                assert!(!body.contains("://evil"), "{body}");
            }
            assert!(
                rendered.text.contains("evil.\u{200c}example"),
                "{}",
                rendered.text
            );
        }
        let rendered = link_mail(
            MailParams::ShareRecipientNotify {
                sender_name: DisplayText::new("Ada"),
                share_name: DisplayText::new("Q4"),
                share_alias: DisplayText::new("abc123"),
                file_names: FileNames::new(["plan.pdf", "notes.txt"]),
                password_protected: false,
            },
            LocaleCode::EnUs,
        );
        assert!(rendered
            .html
            .contains("<br>\u{201c}plan.pdf\u{201d}<br>\u{201c}notes.txt\u{201d}"));
        assert!(
            rendered
                .text
                .contains("\n\u{201c}plan.pdf\u{201d}\n\u{201c}notes.txt\u{201d}"),
            "{}",
            rendered.text
        );
    }

    #[test]
    fn unit_rtl_text_parts_isolate_values() {
        let params = || MailParams::ShareRecipientNotify {
            sender_name: DisplayText::new("Ada Lovelace"),
            share_name: DisplayText::new("Q3 report"),
            share_alias: DisplayText::new("abc123"),
            file_names: FileNames::new(["plan.pdf"]),
            password_protected: false,
        };
        for locale in [LocaleCode::ArSa, LocaleCode::FaIr, LocaleCode::HeIl] {
            let rendered = link_mail(params(), locale);
            assert!(
                rendered.text.contains("\u{2068}Q3 report\u{2069}"),
                "{locale}"
            );
            assert!(
                rendered.subject.contains("\u{2068}Ada Lovelace\u{2069}"),
                "{locale}"
            );
            assert!(!rendered.html.contains('\u{2068}'), "{locale}");
        }
        let english = link_mail(params(), LocaleCode::EnUs);
        assert!(!english.text.contains('\u{2068}'));
        assert!(!english.subject.contains('\u{2068}'));
    }

    #[test]
    fn unit_rtl_html_parts_wrap_values_in_bdi() {
        let params = || MailParams::ShareRecipientNotify {
            sender_name: DisplayText::new("Ada (QA) <b>"),
            share_name: DisplayText::new("Q3 report [final]"),
            share_alias: DisplayText::new("abc123"),
            file_names: FileNames::new(["plan (v2).pdf"]),
            password_protected: false,
        };
        for locale in [LocaleCode::ArSa, LocaleCode::FaIr, LocaleCode::HeIl] {
            let rendered = link_mail(params(), locale);
            let html = &rendered.html;
            assert!(html.contains("<bdi>Q3 report [final]</bdi>"), "{locale}");
            assert!(html.contains("<bdi>Ada (QA) &lt;b&gt;</bdi>"), "{locale}");
            assert!(
                html.contains("<bdi><br>\u{201c}plan (v2).pdf\u{201d}</bdi>"),
                "{locale}"
            );
            assert!(!html.contains("<b>"), "{locale}");
            let title = html
                .split("<title>")
                .nth(1)
                .and_then(|rest| rest.split("</title>").next())
                .unwrap_or_default();
            assert!(!title.contains("bdi"), "{locale}: {title}");
            assert!(!rendered.text.contains("<bdi>"), "{locale}");
            assert!(!rendered.subject.contains("<bdi>"), "{locale}");
        }
        let english = link_mail(params(), LocaleCode::EnUs);
        assert!(!english.html.contains("<bdi>"));
    }

    #[test]
    fn unit_expiry_text_is_minute_precision_utc() {
        assert_eq!(
            expiry_text("2026-12-31T12:00:00.000Z"),
            "2026-12-31 12:00 UTC"
        );
        assert_eq!(expiry_text("soon"), "soon");
    }
}
