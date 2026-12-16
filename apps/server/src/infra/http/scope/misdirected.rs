//! The page a browser gets when it opens Palmyra on an address that is
//! neither the public one nor a local one (421). The API keeps its JSON body;
//! only a page navigation gets this, so a person sees what went wrong instead
//! of raw JSON. Self-contained: no external files, its one style carries the
//! response's CSP nonce, and the public address is deliberately not shown.

use axum::body::Body;
use axum::response::Response;
use http::header::{ACCEPT, ACCEPT_LANGUAGE, CACHE_CONTROL, CONTENT_TYPE};
use http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode};

use crate::infra::http::headers::CspNonce;

const SEC_FETCH_MODE: HeaderName = HeaderName::from_static("sec-fetch-mode");

struct Copy {
    locale: &'static str,
    title: &'static str,
    body: &'static str,
    admin: &'static str,
    address: &'static str,
    reference: &'static str,
}

const COPIES: [Copy; 23] = [
    Copy {
        locale: "en-US",
        title: "This address doesn't belong to this server",
        body: "Open Palmyra with the address your administrator gave you.",
        admin: "Administrators: check the public address, the allowed IP addresses and the local names in Settings → General.",
        address: "Address",
        reference: "Reference",
    },
    Copy {
        locale: "tr-TR",
        title: "Bu adres bu sunucuya ait değil",
        body: "Palmyra'yı yöneticinizin verdiği adresle açın.",
        admin: "Yöneticiler: Ayarlar → Genel bölümünde dış adresi, izin verilen IP adreslerini ve yerel adları kontrol edin.",
        address: "Adres",
        reference: "Başvuru kodu",
    },
    Copy {
        locale: "de-DE",
        title: "Diese Adresse gehört nicht zu diesem Server",
        body: "Öffnen Sie Palmyra über die Adresse, die Sie von Ihrer Administration erhalten haben.",
        admin: "Administration: Prüfen Sie die öffentliche Adresse, die erlaubten IP-Adressen und die lokalen Namen unter Einstellungen → Allgemein.",
        address: "Adresse",
        reference: "Referenz",
    },
    Copy {
        locale: "fr-FR",
        title: "Cette adresse n’appartient pas à ce serveur",
        body: "Ouvrez Palmyra avec l’adresse fournie par votre administrateur.",
        admin: "Administrateurs : vérifiez l’adresse publique, les adresses IP autorisées et les noms locaux dans Paramètres → Général.",
        address: "Adresse",
        reference: "Référence",
    },
    Copy {
        locale: "es-ES",
        title: "Esta dirección no pertenece a este servidor",
        body: "Abre Palmyra con la dirección que te dio tu administrador.",
        admin: "Administradores: revisad la dirección pública, las direcciones IP permitidas y los nombres locales en Ajustes → General.",
        address: "Dirección",
        reference: "Referencia",
    },
    Copy {
        locale: "it-IT",
        title: "Questo indirizzo non appartiene a questo server",
        body: "Apri Palmyra con l’indirizzo fornito dal tuo amministratore.",
        admin: "Amministratori: controllate l’indirizzo pubblico, gli indirizzi IP consentiti e i nomi locali in Impostazioni → Generali.",
        address: "Indirizzo",
        reference: "Riferimento",
    },
    Copy {
        locale: "pt-BR",
        title: "Este endereço não pertence a este servidor",
        body: "Abra o Palmyra com o endereço fornecido pelo seu administrador.",
        admin: "Administradores: verifiquem o endereço público, os endereços IP permitidos e os nomes locais em Configurações → Geral.",
        address: "Endereço",
        reference: "Referência",
    },
    Copy {
        locale: "nl-NL",
        title: "Dit adres hoort niet bij deze server",
        body: "Open Palmyra met het adres dat je van je beheerder hebt gekregen.",
        admin: "Beheerders: controleer het openbare adres, de toegestane IP-adressen en de lokale namen onder Instellingen → Algemeen.",
        address: "Adres",
        reference: "Referentie",
    },
    Copy {
        locale: "sv-SE",
        title: "Den här adressen hör inte till den här servern",
        body: "Öppna Palmyra med adressen du fick av din administratör.",
        admin: "Administratörer: kontrollera den publika adressen, tillåtna IP-adresser och lokala namn under Inställningar → Allmänt.",
        address: "Adress",
        reference: "Referens",
    },
    Copy {
        locale: "pl-PL",
        title: "Ten adres nie należy do tego serwera",
        body: "Otwórz Palmyrę pod adresem podanym przez administratora.",
        admin: "Administratorzy: sprawdźcie adres publiczny, dozwolone adresy IP i nazwy lokalne w Ustawienia → Ogólne.",
        address: "Adres",
        reference: "Identyfikator",
    },
    Copy {
        locale: "ru-RU",
        title: "Этот адрес не принадлежит этому серверу",
        body: "Откройте Palmyra по адресу, который дал вам администратор.",
        admin: "Администраторам: проверьте публичный адрес, разрешённые IP-адреса и локальные имена в разделе Настройки → Общие.",
        address: "Адрес",
        reference: "Код обращения",
    },
    Copy {
        locale: "uk-UA",
        title: "Ця адреса не належить цьому серверу",
        body: "Відкрийте Palmyra за адресою, яку надав ваш адміністратор.",
        admin: "Адміністраторам: перевірте публічну адресу, дозволені IP-адреси та локальні імена в розділі Налаштування → Загальні.",
        address: "Адреса",
        reference: "Код звернення",
    },
    Copy {
        locale: "el-GR",
        title: "Αυτή η διεύθυνση δεν ανήκει σε αυτόν τον διακομιστή",
        body: "Ανοίξτε το Palmyra με τη διεύθυνση που σας έδωσε ο διαχειριστής σας.",
        admin: "Διαχειριστές: ελέγξτε τη δημόσια διεύθυνση, τις επιτρεπόμενες διευθύνσεις IP και τα τοπικά ονόματα στις Ρυθμίσεις → Γενικά.",
        address: "Διεύθυνση",
        reference: "Κωδικός αναφοράς",
    },
    Copy {
        locale: "ar-SA",
        title: "هذا العنوان لا يخص هذا الخادم",
        body: "افتح Palmyra باستخدام العنوان الذي زوّدك به المسؤول.",
        admin: "للمسؤولين: تحقّقوا من العنوان العام وعناوين IP المسموح بها والأسماء المحلية في الإعدادات ← عام.",
        address: "العنوان",
        reference: "المرجع",
    },
    Copy {
        locale: "he-IL",
        title: "הכתובת הזו אינה שייכת לשרת הזה",
        body: "פתחו את Palmyra בכתובת שקיבלתם ממנהל המערכת.",
        admin: "מנהלים: בדקו את הכתובת הציבורית, כתובות ה-IP המותרות והשמות המקומיים בהגדרות ← כללי.",
        address: "כתובת",
        reference: "מזהה",
    },
    Copy {
        locale: "fa-IR",
        title: "این نشانی متعلق به این سرور نیست",
        body: "Palmyra را با نشانی‌ای که مدیرتان داده است باز کنید.",
        admin: "مدیران: نشانی عمومی، نشانی‌های IP مجاز و نام‌های محلی را در تنظیمات ← عمومی بررسی کنید.",
        address: "نشانی",
        reference: "شناسه",
    },
    Copy {
        locale: "hi-IN",
        title: "यह पता इस सर्वर का नहीं है",
        body: "Palmyra को उस पते से खोलें जो आपके व्यवस्थापक ने दिया है।",
        admin: "व्यवस्थापक: सेटिंग्स → सामान्य में सार्वजनिक पता, अनुमत IP पते और स्थानीय नाम जाँचें।",
        address: "पता",
        reference: "संदर्भ",
    },
    Copy {
        locale: "id-ID",
        title: "Alamat ini bukan milik server ini",
        body: "Buka Palmyra dengan alamat yang diberikan administrator Anda.",
        admin: "Administrator: periksa alamat publik, alamat IP yang diizinkan, dan nama lokal di Pengaturan → Umum.",
        address: "Alamat",
        reference: "Referensi",
    },
    Copy {
        locale: "ja-JP",
        title: "このアドレスはこのサーバーのものではありません",
        body: "管理者から伝えられたアドレスで Palmyra を開いてください。",
        admin: "管理者の方へ：設定 → 一般 で公開アドレス、許可する IP アドレス、ローカル名を確認してください。",
        address: "アドレス",
        reference: "参照番号",
    },
    Copy {
        locale: "ko-KR",
        title: "이 주소는 이 서버의 주소가 아닙니다",
        body: "관리자가 알려 준 주소로 Palmyra를 여세요.",
        admin: "관리자: 설정 → 일반에서 공개 주소, 허용된 IP 주소, 로컬 이름을 확인하세요.",
        address: "주소",
        reference: "참조 번호",
    },
    Copy {
        locale: "th-TH",
        title: "ที่อยู่นี้ไม่ใช่ของเซิร์ฟเวอร์นี้",
        body: "เปิด Palmyra ด้วยที่อยู่ที่ผู้ดูแลระบบให้ไว้",
        admin: "ผู้ดูแลระบบ: ตรวจสอบที่อยู่สาธารณะ ที่อยู่ IP ที่อนุญาต และชื่อในเครือข่ายภายในที่ การตั้งค่า → ทั่วไป",
        address: "ที่อยู่",
        reference: "รหัสอ้างอิง",
    },
    Copy {
        locale: "vi-VN",
        title: "Địa chỉ này không thuộc máy chủ này",
        body: "Hãy mở Palmyra bằng địa chỉ mà quản trị viên đã cung cấp.",
        admin: "Quản trị viên: kiểm tra địa chỉ công khai, các địa chỉ IP được phép và tên nội bộ trong Cài đặt → Chung.",
        address: "Địa chỉ",
        reference: "Mã tham chiếu",
    },
    Copy {
        locale: "zh-CN",
        title: "此地址不属于该服务器",
        body: "请使用管理员提供的地址打开 Palmyra。",
        admin: "管理员：请在“设置 → 常规”中检查公开地址、允许的 IP 地址和本地名称。",
        address: "地址",
        reference: "参考编号",
    },
];

const RTL: [&str; 3] = ["ar", "fa", "he"];

/// A top-level page load: the browser asked for a document, not the API.
pub fn is_navigation(method: &Method, headers: &HeaderMap) -> bool {
    if !matches!(*method, Method::GET | Method::HEAD) {
        return false;
    }
    if headers
        .get(SEC_FETCH_MODE)
        .is_some_and(|mode| mode.as_bytes().eq_ignore_ascii_case(b"navigate"))
    {
        return true;
    }
    headers
        .get(ACCEPT)
        .and_then(|accept| accept.to_str().ok())
        .is_some_and(|accept| accept.contains("text/html"))
}

/// The best of the 23 locales for `Accept-Language`, in the listed order;
/// English when none matches.
fn copy_for(headers: &HeaderMap) -> &'static Copy {
    let english = &COPIES[0];
    let Some(accepted) = headers
        .get(ACCEPT_LANGUAGE)
        .and_then(|value| value.to_str().ok())
    else {
        return english;
    };
    for range in accepted.split(',').take(16) {
        let tag = range.split(';').next().unwrap_or_default().trim();
        if tag.is_empty() || tag == "*" {
            continue;
        }
        let exact = COPIES
            .iter()
            .find(|copy| copy.locale.eq_ignore_ascii_case(tag));
        let primary = tag.split('-').next().unwrap_or_default();
        let by_language = COPIES.iter().find(|copy| {
            copy.locale
                .split('-')
                .next()
                .is_some_and(|language| language.eq_ignore_ascii_case(primary))
        });
        if let Some(copy) = exact.or(by_language) {
            return copy;
        }
    }
    english
}

fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            other => escaped.push(other),
        }
    }
    escaped
}

const STYLE: &str = "\
:root{color-scheme:light dark;--bg:#f5f7f5;--card:#fff;--text:#1f2a24;--muted:#5d6b63;--line:#e3e8e4;--accent:#1f7a45}\
@media (prefers-color-scheme:dark){:root{--bg:#141a16;--card:#1c241f;--text:#e7ede9;--muted:#a3b1a8;--line:#2c3830;--accent:#4cc27e}}\
*{box-sizing:border-box}\
body{margin:0;min-height:100vh;display:flex;align-items:center;justify-content:center;padding:24px;\
background:var(--bg);color:var(--text);font:15px/1.55 system-ui,-apple-system,\"Segoe UI\",Roboto,sans-serif}\
main{max-width:480px;width:100%;background:var(--card);border:1px solid var(--line);border-radius:12px;padding:32px}\
.brand{font-weight:700;color:var(--accent);margin:0 0 16px}\
h1{font-size:20px;line-height:1.3;margin:0 0 12px}\
p{margin:0 0 12px}\
.muted{color:var(--muted);font-size:13px}\
dl{margin:20px 0 0;padding-top:16px;border-top:1px solid var(--line);font-size:13px;color:var(--muted)}\
dt{float:inline-start;margin-inline-end:8px}\
dd{margin:0 0 4px;unicode-bidi:isolate;direction:ltr;text-align:start;word-break:break-all}";

/// The 421 page for one request.
pub fn page(
    headers: &HeaderMap,
    nonce: Option<&CspNonce>,
    host: Option<&str>,
    request_id: Option<&str>,
) -> Response {
    let copy = copy_for(headers);
    let language = copy.locale.split('-').next().unwrap_or("en");
    let direction = if RTL.contains(&language) {
        "rtl"
    } else {
        "ltr"
    };
    let nonce_attribute = nonce.map_or_else(String::new, |nonce| {
        format!(" nonce=\"{}\"", escape(nonce.as_str()))
    });
    let mut facts = String::new();
    if let Some(host) = host {
        facts.push_str(&format!(
            "<dt>{}:</dt><dd>{}</dd>",
            escape(copy.address),
            escape(host)
        ));
    }
    if let Some(id) = request_id {
        facts.push_str(&format!(
            "<dt>{}:</dt><dd>{}</dd>",
            escape(copy.reference),
            escape(id)
        ));
    }
    let facts = if facts.is_empty() {
        String::new()
    } else {
        format!("<dl>{facts}</dl>")
    };
    let html = format!(
        "<!doctype html><html lang=\"{lang}\" dir=\"{direction}\"><head><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
         <meta name=\"robots\" content=\"noindex\"><title>{title}</title>\
         <style{nonce_attribute}>{STYLE}</style></head><body><main>\
         <p class=\"brand\">Palmyra</p><h1>{title}</h1><p>{body}</p>\
         <p class=\"muted\">{admin}</p>{facts}</main></body></html>",
        lang = escape(copy.locale),
        title = escape(copy.title),
        body = escape(copy.body),
        admin = escape(copy.admin),
    );
    let mut response = Response::new(Body::from(html));
    *response.status_mut() = StatusCode::MISDIRECTED_REQUEST;
    let response_headers = response.headers_mut();
    response_headers.insert(
        CONTENT_TYPE,
        HeaderValue::from_static("text/html; charset=utf-8"),
    );
    response_headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}
