//! Обмен с телефоном по домашней сети: iPhone через приложение «Команды», Android через HTTP Shortcuts.
//!
//! Телефоны не дают программам читать буфер в фоне, поэтому обмен начинает сам телефон:
//! `POST /<ключ>` присылает текст, `GET /<ключ>` забирает последний текст с компьютера.
//! Ключ случайный, запросы не из локальной сети отклоняются. Соединение не зашифровано (HTTP).

use std::{
    fs,
    io::{self, Read},
    net::{IpAddr, Ipv4Addr, TcpListener, TcpStream},
    path::Path,
    sync::{Arc, Mutex, PoisonError},
    thread::{self, JoinHandle},
    time::Duration,
};

use textcopilot::{
    i18n::{self, Ui},
    trf,
};
use tiny_http::{Header, Method, Request, Response, Server};
use windows::Win32::{
    NetworkManagement::{
        IpHelper::{
            GAA_FLAG_INCLUDE_GATEWAYS, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_MULTICAST,
            GetAdaptersAddresses, IF_TYPE_ETHERNET_CSMACD, IF_TYPE_IEEE80211, IP_ADAPTER_ADDRESSES_LH,
        },
        Ndis::IfOperStatusUp,
    },
    Networking::WinSock::{AF_INET, SOCKADDR_IN},
    Security::Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom},
};

use crate::{
    android,
    store::{protect, unprotect},
};

const MAX_BYTES: u64 = 1024 * 1024;
const PAGE: &str = include_str!("phone.html");

/// Ключ, если обмен включён.
pub fn load_key(path: &Path) -> Option<String> {
    String::from_utf8(unprotect(&fs::read(path).ok()?).ok()?).ok().filter(|k| k.len() == 32)
}

/// Создаёт новый ключ. Прежние команды на телефоне после этого не работают.
pub fn create_key(path: &Path) -> io::Result<String> {
    let mut bytes = [0u8; 16];
    unsafe { BCryptGenRandom(None, &mut bytes, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }.ok()?;
    let key: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    fs::write(path, protect(key.as_bytes())?)?;
    Ok(key)
}

pub struct Phone {
    server: Option<Arc<Server>>,
    thread: Option<JoinHandle<()>>,
    latest: Arc<Mutex<Option<String>>>,
    pub key: String,
    port: u16,
}

impl Phone {
    /// `on_text` вызывается в потоке сервера.
    pub fn start(port: u16, key: String, on_text: impl Fn(String) + Send + 'static) -> Result<Self, String> {
        let server = Server::http((Ipv4Addr::UNSPECIFIED, port)).map_err(|e| {
            trf!(
                "Не удалось открыть порт {port} для телефона: {e}",
                "Could not open port {port} for the phone: {e}",
                "Portul {port} pentru telefon nu a putut fi deschis: {e}"
            )
        })?;
        let server = Arc::new(server);
        let latest = Arc::new(Mutex::new(None));
        let port = server.server_addr().to_ip().map_or(port, |a| a.port());
        let thread = thread::spawn({
            let (server, latest, key) = (server.clone(), latest.clone(), key.clone());
            move || {
                for request in server.incoming_requests() {
                    serve(request, &key, port, &latest, &on_text);
                }
            }
        });
        Ok(Self { server: Some(server), thread: Some(thread), latest, key, port })
    }

    /// Текст, который телефон получит в ответ на запрос.
    pub fn set_latest(&self, text: Option<&str>) {
        let mut latest = self.latest.lock().unwrap_or_else(PoisonError::into_inner);
        if latest.as_deref() != text {
            *latest = text.map(str::to_owned);
        }
    }

    /// Адрес страницы настройки. `None`, если компьютер не в локальной сети.
    pub fn address(&self) -> Option<String> {
        Some(format!("http://{}:{}/{}/", local_address()?, self.port, self.key))
    }
}

impl Drop for Phone {
    fn drop(&mut self) {
        let Some(server) = self.server.take() else { return };
        server.unblock();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        drop(server);
        // tiny_http закрывает порт только после ещё одного соединения и сам подключается к 0.0.0.0,
        // а Windows такой адрес не принимает. Без этого порт остался бы открытым.
        for _ in 0..50 {
            let _ = TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, self.port).into(), Duration::from_millis(100));
            if TcpListener::bind((Ipv4Addr::UNSPECIFIED, self.port)).is_ok() {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
    }
}

fn serve(mut request: Request, key: &str, port: u16, latest: &Mutex<Option<String>>, on_text: &impl Fn(String)) {
    let ui = language(&request);
    let local = request.remote_addr().is_some_and(|a| is_local(a.ip()));
    let path = request.url().trim_start_matches('/').to_owned();
    let (given, page) = path.split_once('/').unwrap_or((&path, ""));
    if !local || !same(given, key) {
        reply(request, 403, ui.pick("Неверный адрес или ключ", "Wrong address or key", "Adresă sau cheie greșită"));
        return;
    }
    match (request.method(), page) {
        (Method::Get, "") if path.ends_with('/') => {
            let content = if is_android(&request) {
                ui.pick(
                    include_str!("android.ru.html"),
                    include_str!("android.en.html"),
                    include_str!("android.ro.html"),
                )
            } else {
                ui.pick(include_str!("phone.ru.html"), include_str!("phone.en.html"), include_str!("phone.ro.html"))
            };
            let page = PAGE
                .replace("{{LANG}}", ui.code())
                .replace("{{CONTENT}}", content)
                .replace("{{PORT}}", &port.to_string())
                .replace("{{NAME}}", &computer_name());
            respond(request, 200, &page, "text/html; charset=utf-8");
        }
        // Приложение скачивает файл без Accept-Language, поэтому язык страницы указан в имени.
        (Method::Get, page) if android_file(page).is_some() => {
            let host = header(&request, "Host").unwrap_or_default();
            let commands = android::shortcuts(&format!("http://{host}/{key}"), android_file(page).unwrap_or(ui));
            respond(request, 200, &commands, "application/json");
        }
        (Method::Get, "ping") => reply(request, 200, "ok"),
        (Method::Get, "") => {
            let text = latest.lock().unwrap_or_else(PoisonError::into_inner).clone();
            match text {
                Some(text) => reply(request, 200, &text),
                None => reply(
                    request,
                    404,
                    ui.pick(
                        "На компьютере пока нет скопированного текста",
                        "No text has been copied on the computer yet",
                        "Pe calculator nu a fost copiat încă niciun text",
                    ),
                ),
            }
        }
        (Method::Post, "") => {
            let json = header(&request, "Content-Type").is_some_and(|kind| kind.contains("application/json"));
            let mut body = Vec::new();
            if request.as_reader().take(MAX_BYTES + 1).read_to_end(&mut body).is_err() {
                return;
            }
            match text_from(&body, json, ui) {
                Ok(text) => {
                    on_text(text);
                    reply(
                        request,
                        200,
                        ui.pick("Отправлено на компьютер", "Sent to the computer", "Trimis la calculator"),
                    );
                }
                Err((status, message)) => reply(request, status, message),
            }
        }
        _ => reply(request, 404, ui.pick("Нет такой страницы", "No such page", "Pagina nu există")),
    }
}

/// Язык самого телефона: так названия действий на странице совпадают с тем, что показывает телефон.
fn language(request: &Request) -> Ui {
    preferred(header(request, "Accept-Language").unwrap_or_default())
}

fn header<'a>(request: &'a Request, name: &'static str) -> Option<&'a str> {
    request.headers().iter().find(|h| h.field.equiv(name)).map(|h| h.value.as_str())
}

fn is_android(request: &Request) -> bool {
    header(request, "User-Agent").is_some_and(|agent| agent.contains("Android"))
}

/// Язык из имени файла с командами: `android-ru.json`.
fn android_file(page: &str) -> Option<Ui> {
    Ui::from_code(page.strip_prefix("android-")?.strip_suffix(".json")?)
}

/// Первый знакомый язык из заголовка. Если таких нет, язык программы.
fn preferred(header: &str) -> Ui {
    header.split(',').find_map(|part| Ui::from_code(part.split(';').next()?.trim())).unwrap_or_else(i18n::current)
}

/// «Команды» присылают JSON с полем `text`. Обычный текст тоже подходит.
fn text_from(body: &[u8], json: bool, ui: Ui) -> Result<String, (u16, &'static str)> {
    if body.len() as u64 > MAX_BYTES {
        return Err((413, ui.pick("Текст больше 1 МБ", "The text is larger than 1 MB", "Textul depășește 1 MB")));
    }
    let text = if json {
        serde_json::from_slice::<serde_json::Value>(body).ok().and_then(|v| Some(v.get("text")?.as_str()?.to_owned()))
    } else {
        String::from_utf8(body.to_vec()).ok()
    };
    match text {
        // Нулевой символ оборвал бы текст в буфере обмена.
        Some(text) if !text.contains('\0') && !text.trim().is_empty() => Ok(text),
        Some(text) if text.trim().is_empty() => Err((
            400,
            ui.pick("Буфер телефона пуст", "The phone clipboard is empty", "Clipboardul telefonului este gol"),
        )),
        _ => Err((
            415,
            ui.pick(
                "Пока можно отправить только текст",
                "Only text can be sent for now",
                "Deocamdată se poate trimite doar text",
            ),
        )),
    }
}

fn reply(request: Request, status: u16, text: &str) {
    respond(request, status, text, "text/plain; charset=utf-8");
}

fn respond(request: Request, status: u16, text: &str, kind: &str) {
    let mut response = Response::from_string(text).with_status_code(status);
    // `no-referrer`: ключ из адреса страницы не должен уйти на другой сайт.
    for (name, value) in [("Content-Type", kind), ("Cache-Control", "no-store"), ("Referrer-Policy", "no-referrer")] {
        if let Ok(header) = Header::from_bytes(name, value) {
            response = response.with_header(header);
        }
    }
    let _ = request.respond(response);
}

/// Сравнение, время которого не зависит от места первого различия.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |diff, (a, b)| diff | (a ^ b)) == 0
}

fn is_local(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => ip.is_private() || ip.is_loopback() || ip.is_link_local(),
        IpAddr::V6(ip) => ip.is_loopback(),
    }
}

/// Имя для адреса `имя.local`: он не меняется, когда роутер выдаёт компьютеру другой IP.
fn computer_name() -> String {
    std::env::var("COMPUTERNAME")
        .ok()
        .filter(|n| n.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
        .unwrap_or_default()
}

/// Адрес в домашней сети: Wi-Fi или кабель с выходом на роутер. Адаптеры VPN пропускаются.
fn local_address() -> Option<Ipv4Addr> {
    let flags = GAA_FLAG_INCLUDE_GATEWAYS | GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
    let mut size = 32 * 1024u32;
    // u64 вместо u8: структуры должны быть выровнены.
    let mut buffer = vec![0u64; size as usize / 8];
    let first = buffer.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
    if unsafe { GetAdaptersAddresses(AF_INET.0.into(), flags, None, Some(first), &mut size) } != 0 {
        return None;
    }
    let mut found: Vec<Ipv4Addr> = Vec::new();
    let mut next = first.cast_const();
    while let Some(adapter) = unsafe { next.as_ref() } {
        next = adapter.Next;
        let real = matches!(adapter.IfType, IF_TYPE_ETHERNET_CSMACD | IF_TYPE_IEEE80211);
        if !real || adapter.OperStatus != IfOperStatusUp || adapter.FirstGatewayAddress.is_null() {
            continue;
        }
        let mut address = adapter.FirstUnicastAddress.cast_const();
        while let Some(unicast) = unsafe { address.as_ref() } {
            address = unicast.Next;
            let socket = unsafe { &*unicast.Address.lpSockaddr.cast::<SOCKADDR_IN>() };
            let ip = Ipv4Addr::from(u32::from_be(unsafe { socket.sin_addr.S_un.S_addr }));
            if ip.is_private() {
                found.push(ip);
            }
        }
    }
    // Домашние роутеры почти всегда раздают 192.168.*, а 172.16.* обычно у виртуальных машин.
    found.sort_by_key(|ip| match ip.octets()[0] {
        192 => 0,
        10 => 1,
        _ => 2,
    });
    found.first().copied()
}

#[cfg(test)]
mod tests {
    use std::{io::Write, sync::mpsc};

    use super::*;

    fn call(port: u16, method: &str, path: &str, kind: &str, body: &str) -> (u16, String) {
        let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        write!(
            stream,
            "{method} {path} HTTP/1.1\r\nHost: pc\r\nConnection: close\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        let (head, body) = answer.split_once("\r\n\r\n").unwrap();
        (head.split(' ').nth(1).unwrap().parse().unwrap(), body.to_owned())
    }

    #[test]
    fn exchange_needs_the_key() {
        let key = "0123456789abcdef0123456789abcdef";
        let (sender, texts) = mpsc::channel();
        let phone = Phone::start(0, key.into(), move |t| sender.send(t).unwrap()).unwrap();
        let port = phone.port;
        let path = format!("/{key}");
        let json = "application/json";

        assert_eq!(call(port, "GET", &path, "", "").0, 404);
        phone.set_latest(Some("с компьютера"));
        assert_eq!(call(port, "GET", &path, "", ""), (200, "с компьютера".into()));
        assert_eq!(call(port, "POST", &path, json, r#"{"text":"с айфона 👋"}"#).0, 200);
        assert_eq!(texts.recv().unwrap(), "с айфона 👋");
        assert_eq!(call(port, "POST", &path, "text/plain", "просто текст").0, 200);
        assert_eq!(texts.recv().unwrap(), "просто текст");

        assert_eq!(call(port, "POST", &path, json, r#"{"text":" "}"#).0, 400);
        assert_eq!(call(port, "POST", &path, json, "не json").0, 415);
        for wrong in ["/", "/0123", "/0123456789abcdef0123456789abcdee", "/../"] {
            assert_eq!(call(port, "GET", wrong, "", "").0, 403, "{wrong}");
            assert_eq!(call(port, "POST", wrong, json, r#"{"text":"чужой"}"#).0, 403, "{wrong}");
        }
        assert!(texts.try_recv().is_err());
        let (status, page) = call(port, "GET", &format!("{path}/"), "", "");
        assert!(status == 200 && !page.contains("{{"));

        // Команды для Android: тот же адрес и ключ, язык из имени файла.
        let (status, file) = call(port, "GET", &format!("{path}/android-ro.json"), "", "");
        let file: serde_json::Value = serde_json::from_str(&file).unwrap();
        let commands = &file["categories"][0]["shortcuts"];
        assert_eq!((status, commands[0]["url"].as_str()), (200, Some(format!("http://pc{path}").as_str())));
        assert_eq!(commands[1]["name"], "De pe calculator");
        assert_eq!(commands[0]["bodyContent"], format!("{{{{{}}}}}", file["variables"][0]["id"].as_str().unwrap()));
        assert_eq!(call(port, "GET", &format!("{path}/android-de.json"), "", "").0, 404);

        drop(phone);
        assert!(TcpStream::connect((Ipv4Addr::LOCALHOST, port)).is_err(), "порт должен закрыться");
        Phone::start(port, key.into(), |_| {}).expect("обмен должен включаться снова");
    }

    #[test]
    fn page_speaks_the_language_of_the_phone() {
        assert_eq!(preferred("ro-MD,ro;q=0.9,en;q=0.8"), Ui::Ro);
        assert_eq!(preferred("uk-UA, en-US;q=0.7"), Ui::En);
        assert_eq!(preferred(""), i18n::current());
    }

    #[test]
    fn only_the_local_network_is_served() {
        assert!(is_local("192.168.1.5".parse().unwrap()));
        assert!(!is_local("8.8.8.8".parse().unwrap()));
        assert!(!is_local("2001:db8::1".parse().unwrap()));
    }

    #[test]
    fn key_is_random_and_encrypted() {
        let path = std::env::temp_dir().join(format!("clipcopilot-key-{}", std::process::id()));
        assert_eq!(load_key(&path), None);
        let key = create_key(&path).unwrap();
        assert_eq!(load_key(&path).as_ref(), Some(&key));
        assert_ne!(create_key(&path).unwrap(), key);
        let _ = fs::remove_file(&path);
    }
}
