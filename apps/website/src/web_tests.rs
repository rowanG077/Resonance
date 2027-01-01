use super::*;
use crate::model::MIB;
use crate::tests::manifest as package;
use http_body_util::BodyExt;
use serde_json::Value;
use serde_json::json;
use std::{
    collections::BTreeMap,
    io::{Cursor, Write},
};
use tower::ServiceExt;

const PASSWORD: &str = "correct horse battery staple";
const FORM: &str = "application/x-www-form-urlencoded";

struct Reply {
    request: String,
    status: StatusCode,
    headers: HeaderMap,
    body: Vec<u8>,
}
impl Reply {
    #[track_caller]
    fn expect(&self, status: StatusCode) {
        assert_eq!(
            self.status,
            status,
            "{}: {}",
            self.request,
            String::from_utf8_lossy(&self.body)
        );
    }

    #[track_caller]
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or_else(|error| {
            panic!(
                "{} returned invalid JSON ({error})\n{}",
                self.request,
                self.text()
            )
        })
    }

    #[track_caller]
    fn ok_json(&self) -> Value {
        self.expect(StatusCode::OK);
        self.json()
    }

    #[track_caller]
    fn upload_id(&self) -> String {
        self.ok_json()["id"].as_str().unwrap().to_owned()
    }

    #[track_caller]
    fn bad_request(&self, detail: &str) -> Value {
        self.expect(StatusCode::BAD_REQUEST);
        let body = self.json();
        assert!(
            body["error"]
                .as_str()
                .is_some_and(|message| message.contains(detail)),
            "{} missing {detail:?} in {body}",
            self.request
        );
        body
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    #[track_caller]
    fn expect_text(&self, part: &str) {
        let body = self.text();
        assert!(
            body.contains(part),
            "{} missing {part:?} in {body}",
            self.request
        );
    }

    #[track_caller]
    fn header(&self, key: &str) -> &str {
        self.headers[key].to_str().unwrap()
    }
}

// Routes in each scenario run in order on the same cookie jar.
macro_rules! expect_http {
    ($($request:expr => $status:ident;)+) => {
        $($request.await.expect(StatusCode::$status);)+
    };
}

#[derive(Clone)]
struct Browser {
    app: Router,
    cookies: BTreeMap<String, String>,
    peer: std::net::SocketAddr,
    client_ip: Option<String>,
}
impl Browser {
    fn new(app: Router) -> Self {
        Self {
            app,
            cookies: BTreeMap::new(),
            peer: "127.0.0.1:1234".parse().unwrap(),
            client_ip: None,
        }
    }

    fn csrf(&self) -> &str {
        self.cookies
            .get("resonance_csrf")
            .map(String::as_str)
            .unwrap_or_default()
    }

    async fn account(app: &Router, username: &str) -> Self {
        let mut client = Self::new(app.clone());
        client.register(username).await;
        client
    }

    async fn uploader(app: &Router, config: &Config, username: &str) -> Self {
        let client = Self::account(app, username).await;
        approve_uploader(config, username);
        client
    }

    async fn admin(app: &Router, config: &Config, username: &str) -> Self {
        let client = Self::account(app, username).await;
        set_admin(config, username, true).unwrap();
        client
    }

    async fn request(
        &mut self,
        method: &str,
        path: &str,
        content_type: &str,
        body: Vec<u8>,
    ) -> Reply {
        let mut request = Request::builder()
            .method(method)
            .uri(path)
            .header(header::CONTENT_TYPE, content_type)
            .header("x-csrf-token", self.csrf())
            .header(
                header::COOKIE,
                self.cookies
                    .iter()
                    .map(|(k, v)| format!("{k}={v}"))
                    .collect::<Vec<_>>()
                    .join("; "),
            )
            .body(Body::from(body))
            .unwrap();
        request
            .extensions_mut()
            .insert(axum::extract::ConnectInfo(self.peer));
        if let Some(client_ip) = &self.client_ip {
            request
                .headers_mut()
                .insert("x-resonance-client-ip", client_ip.parse().unwrap());
        }
        let response = self.app.clone().oneshot(request).await.unwrap();
        for value in response.headers().get_all(header::SET_COOKIE) {
            let (name, value) = value
                .to_str()
                .unwrap()
                .split(';')
                .next()
                .unwrap()
                .split_once('=')
                .unwrap();
            self.cookies.insert(name.into(), value.into());
        }
        let (parts, body) = response.into_parts();
        Reply {
            request: format!("{method} {path}"),
            status: parts.status,
            headers: parts.headers,
            body: body.collect().await.unwrap().to_bytes().to_vec(),
        }
    }

    async fn get(&mut self, path: &str) -> Reply {
        self.request("GET", path, "", vec![]).await
    }

    async fn post(&mut self, path: &str, fields: &[(&str, &str)]) -> Reply {
        let mut form = fields.to_vec();
        form.push(("csrf", self.csrf()));
        let body = serde_urlencoded::to_string(form).unwrap();
        self.request("POST", path, FORM, body.into_bytes()).await
    }

    async fn policy(&mut self, config: &Config, name: &str, changes: &[(&str, &str)]) -> Reply {
        let id = account_id(config, name);
        let current = moderation::policy(&open_db(config).unwrap(), id).unwrap();
        let mut fields = BTreeMap::from([
            ("status", current.status),
            ("quota_mib", current.quota_mib.to_string()),
            ("daily_mib", current.daily_mib.to_string()),
            ("zip_mib", current.limits.zip_mib.to_string()),
            ("expanded_mib", current.limits.expanded_mib.to_string()),
        ]);
        fields.extend(changes.iter().map(|(k, v)| (*k, v.to_string())));
        let fields: Vec<_> = fields.iter().map(|(k, v)| (*k, v.as_str())).collect();
        self.post(&format!("/admin/accounts/{id}"), &fields).await
    }

    async fn limits(&mut self, config: &Config, name: &str, zip: &str, expanded: &str) {
        let limits = [("zip_mib", zip), ("expanded_mib", expanded)];
        self.policy(config, name, &limits)
            .await
            .expect(StatusCode::SEE_OTHER);
    }

    async fn part(&mut self, path: &str, number: u32, bytes: Vec<u8>) -> Reply {
        self.request("PUT", &format!("{path}/parts/{number}"), "", bytes)
            .await
    }

    async fn credentials(&mut self, path: &str, username: &str, password: &str) -> Reply {
        self.post(path, &[("username", username), ("password", password)])
            .await
    }

    async fn register(&mut self, username: &str) {
        expect_http! {
            self.get("/account/register") => OK;
            self.credentials("/account/register", username, PASSWORD) => SEE_OTHER;
        }
    }

    async fn start_upload(
        &mut self,
        mod_id: &str,
        version: &str,
        size: u64,
        fingerprint: String,
    ) -> Reply {
        let metadata = json!({
            "mod_id": if mod_id.is_empty() {None} else {Some(mod_id)},
            "title":"Moonlit battle", "summary":"A fresh look for the battle interface.",
            "description":"An original UI mod. <script>alert('unsafe')</script> is plain text.",
            "category":"Visuals", "version":version, "resonance_version":"0.4.0", "content_version":102, "rights":true
        });
        self.post_metadata(metadata, size, fingerprint).await
    }

    async fn post_metadata(&mut self, metadata: Value, size: u64, fingerprint: String) -> Reply {
        let data = json!({"metadata":metadata, "size":size, "fingerprint":fingerprint});
        self.request(
            "POST",
            "/api/v1/uploads",
            "application/json",
            serde_json::to_vec(&data).unwrap(),
        )
        .await
    }

    /// Keep a small archive in the uploading state for cancellation and recovery checks.
    async fn begin_small_upload(&mut self, name: &str, version: &str, zip: &[u8]) -> String {
        let size = zip.len() as u64;
        assert!(size <= PART_BYTES);
        self.start_upload(name, version, size, hash(zip).repeat(2))
            .await
            .upload_id()
    }

    async fn assert_no_mods(&mut self, path: &str) {
        assert_eq!(self.get(path).await.ok_json()["mods"], json!([]), "{path}");
    }

    async fn finish(&mut self, id: &str) -> Reply {
        let response = self
            .post(&format!("/api/v1/uploads/{id}/complete"), &[])
            .await;
        if response.status != StatusCode::OK {
            return response;
        }
        for _ in 0..1000 {
            let response = self.get(&format!("/api/v1/uploads/{id}")).await;
            match response.json()["status"].as_str().unwrap() {
                "submitted" => return response,
                "failed" => {
                    return Reply {
                        status: StatusCode::BAD_REQUEST,
                        ..response
                    };
                }
                _ => tokio::time::sleep(std::time::Duration::from_millis(10)).await,
            }
        }
        panic!("Upload did not finish");
    }

    async fn upload(&mut self, mod_id: &str, version: &str, archive: &[u8]) -> Reply {
        self.upload_from(mod_id, version, Cursor::new(archive))
            .await
    }

    async fn upload_from(
        &mut self,
        mod_id: &str,
        version: &str,
        mut file: impl Read + Seek,
    ) -> Reply {
        let size = file.seek(std::io::SeekFrom::End(0)).unwrap();
        file.rewind().unwrap();
        let mut first = vec![0u8; PART_BYTES.min(size) as usize];
        file.read_exact(&mut first).unwrap();
        let last_at = ((size - 1) / PART_BYTES) * PART_BYTES;
        file.seek(std::io::SeekFrom::Start(last_at)).unwrap();
        let mut last = Vec::new();
        file.read_to_end(&mut last).unwrap();
        let response = self
            .start_upload(
                mod_id,
                version,
                size,
                format!("{}{}", hash(&first), hash(&last)),
            )
            .await;
        if response.status != StatusCode::OK {
            return response;
        }
        let id = response.upload_id();
        file.rewind().unwrap();
        for part in 1..=size.div_ceil(PART_BYTES) as u32 {
            let mut bytes = vec![0; crate::model::part_length(size, part).unwrap()];
            file.read_exact(&mut bytes).unwrap();
            let response = self
                .request(
                    "PUT",
                    &format!("/api/v1/uploads/{id}/parts/{part}"),
                    "application/octet-stream",
                    bytes,
                )
                .await;
            if response.status != StatusCode::OK {
                return response;
            }
        }
        self.finish(&id).await
    }
}

impl Config {
    fn upload_path(&self, id: &str) -> PathBuf {
        self.data.join("uploads").join(format!("{id}.zip"))
    }

    #[track_caller]
    fn assert_no_uploads(&self) {
        let uploads = std::fs::read_dir(self.data.join("uploads")).unwrap();
        let names: Vec<_> = uploads.map(|entry| entry.unwrap().file_name()).collect();
        assert!(names.is_empty(), "remaining uploads {names:?}");
    }
}

// Bypass the cookie jar for anonymous downloads and deliberately malformed requests.
async fn raw(app: &Router, request: axum::http::request::Builder, status: StatusCode) -> Response {
    let request = request.body(Body::empty()).unwrap();
    let route = format!("{} {}", request.method(), request.uri());
    let response = app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), status, "{route}");
    response
}

fn download_path<'a>(release: &'a Value, origin: &str) -> &'a str {
    release["download_url"]
        .as_str()
        .unwrap()
        .strip_prefix(origin)
        .unwrap()
}

fn database(config: &Config) -> Connection {
    Connection::open(config.data.join("website.sqlite3")).unwrap()
}
fn offline(config: &Config) -> Router {
    router_with_releases(config.clone(), releases::ReleaseCache::offline()).unwrap()
}
fn setup() -> (tempfile::TempDir, Config, Router) {
    let data = tempfile::tempdir().unwrap();
    let config = Config {
        data: data.path().to_owned(),
        public_url: "https://mods.example.test".into(),
        registration_open: true,
        disk_reserve_bytes: 0,
        trusted_proxies: vec![],
    };
    let app = offline(&config);
    (data, config, app)
}
fn archive(files: &[(&str, &[u8])]) -> Vec<u8> {
    release_archive(&package("moonlit-battle", "1.0.0", "0.4"), files)
}
fn write_mod_files(writer: &mut zip::ZipWriter<impl Write + Seek>, metadata: &[u8]) {
    let options = zip::write::SimpleFileOptions::default();
    writer.start_file("mod.jsonc", options).unwrap();
    writer.write_all(metadata).unwrap();
    writer.start_file("README.md", options).unwrap();
    writer.write_all(b"![Preview](readme-only.png)").unwrap();
}
fn release_archive(metadata: &[u8], files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    write_mod_files(&mut writer, metadata);
    for (name, bytes) in files {
        writer
            .start_file(
                *name,
                zip::write::SimpleFileOptions::default()
                    .compression_method(zip::CompressionMethod::Stored),
            )
            .unwrap();
        writer.write_all(bytes).unwrap();
    }
    writer.finish().unwrap().into_inner()
}

fn single_worker() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .max_blocking_threads(1)
        .build()
        .unwrap()
}

// Wait for the worker to block before starting any request. Await the
// returned future to release the worker and observe its completion.
async fn stall_worker() -> impl Future<Output = ()> {
    let (release, wait) = std::sync::mpsc::channel();
    let (started, ready) = tokio::sync::oneshot::channel();
    let worker = tokio::task::spawn_blocking(move || {
        started.send(()).unwrap();
        wait.recv().unwrap();
    });
    ready.await.unwrap();
    async move {
        release.send(()).unwrap();
        worker.await.unwrap();
    }
}

async fn pending<F: Future>(request: F) -> std::pin::Pin<Box<F>> {
    let mut request = Box::pin(request);
    std::future::poll_fn(|cx| {
        assert!(request.as_mut().poll(cx).is_pending());
        std::task::Poll::Ready(())
    })
    .await;
    request
}

#[test]
fn cancelled_completion_still_submits_the_release() {
    // Hold the sole blocking worker so cancellation happens deterministically
    // after completion is queued, before its database transition runs.
    single_worker().block_on(async {
        let (_data, config, app) = setup();
        let mut owner = Browser::uploader(&app, &config, "owner").await;
        let bytes = archive(&[("ui/settings.jsonc", b"{}")]);
        let id = owner.begin_small_upload("", "1.0.0", &bytes).await;
        expect_http! {
            owner.request("PUT", &format!("/api/v1/uploads/{id}/parts/1"), "", bytes) => OK;
        }

        let release = stall_worker().await;
        let path = format!("/api/v1/uploads/{id}/complete");
        drop(pending(owner.post(&path, &[])).await);
        release.await;

        // Poll only status: a second completion request must not be needed.
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            loop {
                let response = owner.get(&format!("/api/v1/uploads/{id}")).await;
                response.expect(StatusCode::OK);
                match response.json()["status"].as_str().unwrap() {
                    "submitted" => break,
                    "uploading" | "validating" => {
                        tokio::time::sleep(std::time::Duration::from_millis(10)).await
                    }
                    status => panic!("Unexpected upload status: {status}"),
                }
            }
        })
        .await
        .expect("Cancelled completion left the upload without a validation worker");
    });
}

#[test]
fn homepage_selects_three_visible_mods_with_their_latest_approved_release() {
    let (_data, config, _app) = setup();
    let conn = initialize(&config).unwrap();
    conn.execute_batch(
        "INSERT INTO users (id,username,password_hash) VALUES (1,'owner','unused'),(2,'suspended','unused');
         INSERT INTO author_policy (user_id,status) VALUES (2,'suspended');",
    )
    .unwrap();
    for (id, owner, published, review) in [
        ("oldest", 1, true, "approved"),
        ("third", 1, true, "approved"),
        ("second", 1, true, "approved"),
        ("first", 1, true, "approved"),
        ("hidden", 1, false, "approved"),
        ("suspended", 2, true, "approved"),
        ("pending", 1, true, "pending"),
        ("rejected", 1, true, "rejected"),
        ("empty", 1, true, ""),
    ] {
        conn.execute(
            "INSERT INTO mods (id,owner_id,title,summary,description,category,published)
             VALUES (?1,?2,?1,'Summary','Description','Visuals',?3)",
            params![id, owner, published],
        )
        .unwrap();
        if review.is_empty() {
            continue;
        }
        for (version, status) in [("1.0.0", review), ("2.0.0", review), ("3.0.0", "pending")] {
            let release = format!("{id}-{version}");
            conn.execute(
                "INSERT INTO releases (id,mod_id,version,resonance_version,content_version,filename,sha256,size)
                 VALUES (?1,?2,?3,'0.4.0',1,?1,'unused',1024)",
                params![release, id, version],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO release_reviews (release_id,status,metadata) VALUES (?1,?2,'{}')",
                params![release, status],
            )
            .unwrap();
        }
    }
    let cards = featured_mods(&conn).unwrap();
    assert_eq!(
        cards
            .iter()
            .map(|card| card["id"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["first", "second", "third"]
    );
    for card in cards {
        assert_eq!(card["author"], "owner");
        assert_eq!(card["releases"], json!([{"version":"2.0.0","size":1024}]));
    }
}

#[tokio::test]
async fn complete_mod_lifecycle_with_persistence_and_owner_isolation() {
    let (_data, config, app) = setup();
    let mut public = Browser::new(app.clone());
    for path in [
        "/",
        "/mods",
        "/account/login",
        "/account/register",
        "/static/style.css",
        "/static/kalam-OFL.txt",
        "/static/resonance.svg",
        "/static/menu-pattern.svg",
        "/static/window-frame.svg",
        "/api/v1/mods",
        "/manifest.json",
    ] {
        expect_http! { public.get(path) => OK; }
    }
    public
        .get("/")
        .await
        .expect_text("Resonance/releases/latest");
    expect_http! {
        public.get("/dashboard") => SEE_OTHER;
        public.get("/mods/new") => SEE_OTHER;
        public.upload("", "1.0.0", b"bad zip") => UNAUTHORIZED;
    }
    let mut alice = Browser::uploader(&app, &config, "Alice").await;
    expect_http! {
        alice.get("/mods/new") => OK;
        alice.upload("", "1.0.0", b"bad zip") => BAD_REQUEST;
    }
    public.assert_no_mods("/api/v1/mods").await;
    let larger_asset = vec![b' '; 20 * 1024];
    let zip = archive(&[
        ("ui/custom.jsonc", br#"{"original":true}"#),
        ("scripts/additional.sym", &larger_asset),
    ]);
    let upload = alice.upload("", "1.0.0", &zip).await.ok_json();
    approve_releases(&config);
    let page = upload["page_url"].as_str().unwrap();
    let id = page.trim_start_matches("/mods/");
    expect_http! {
        alice.get("/dashboard") => OK;
        alice.get(&format!("/mods/new?mod={id}")) => OK;
    }
    let html = public.get(page).await.text();
    assert!(html.contains("&lt;script&gt;"));
    assert!(!html.contains("<script>"));
    assert!(!html.contains("readme-only.png"));
    assert!(html.contains("<code>moonlit-battle</code>"));
    let search = public.get("/mods?q=Moonlit-Battle").await.text();
    assert!(search.contains("Moonlit battle") && search.contains("<code>moonlit-battle</code>"));
    public
        .get("/mods?q=moonlit&category=Visuals")
        .await
        .expect_text("Moonlit battle");
    public
        .get("/mods?q=missing")
        .await
        .expect_text("No mods found");
    let catalogue = public.get("/api/v1/mods").await.json();
    assert_eq!(catalogue["schema_version"], 1);
    assert_eq!(catalogue["mods"].as_array().unwrap().len(), 1);
    assert_eq!(catalogue["mods"][0]["name"], "moonlit-battle");
    let release = &catalogue["mods"][0]["releases"][0];
    assert_eq!(release["resonance"], "^0.4");
    assert_eq!(release["resonance_version"], "0.4.0");
    assert_eq!(release["sha256"], hash(&zip));
    assert_eq!(release["size"], zip.len());
    assert_eq!(release["content_version"], 102);
    let url = download_path(release, "https://mods.example.test");
    let download = public.get(url).await;
    download.expect(StatusCode::OK);
    assert_eq!(download.headers[header::CONTENT_TYPE], "application/zip");
    assert_eq!(download.body, zip);
    expect_http! {
        public.get(&format!("/api/v1/mods/{id}")) => OK;
        alice.upload(id, "1.0.0", &zip) => BAD_REQUEST;
        alice.upload(id, "0.9.0", &zip) => BAD_REQUEST;
        alice.upload(id, "1.0.0+repacked", &zip) => BAD_REQUEST;
    }
    let renamed = release_archive(&package("another-name", "1.1.0", "0.4"), &[]);
    alice
        .upload(id, "1.1.0", &renamed)
        .await
        .bad_request("moonlit-battle");
    let update = release_archive(&package("moonlit-battle", "1.1.0", ">=0.3, <0.5"), &[]);
    expect_http! { alice.upload(id, "1.1.0", &update) => OK; }
    approve_releases(&config);
    let history = public.get(page).await.text();
    assert!(history.contains("Requires Resonance &gt;=0.3, &lt;0.5"));
    assert!(history.contains("Requires Resonance ^0.4"));
    let mut bob = Browser::uploader(&app, &config, "Bob").await;
    expect_http! { bob.upload(id, "2.0.0", &zip) => FORBIDDEN; }
    bob.upload("", "1.0.0", &zip)
        .await
        .bad_request("already uses");
    expect_http! {
        bob.post(&format!("/mods/{id}/visibility"), &[("published", "false")]) => NOT_FOUND;
        alice.post(&format!("/mods/{id}/visibility"), &[("published", "false")]) => SEE_OTHER;
        public.get(url) => NOT_FOUND;
        public.get(page) => NOT_FOUND;
        bob.get(page) => NOT_FOUND;
        public.get(&format!("/api/v1/mods/{id}")) => NOT_FOUND;
    }
    public.assert_no_mods("/manifest.json").await;
    expect_http! {
        alice.get(page) => OK;
        alice.post(&format!("/mods/{id}/visibility"), &[("published", "true")]) => SEE_OTHER;
    }
    alice.app = offline(&config);
    expect_http! { alice.get("/dashboard") => OK; }
    let catalogue = alice.get("/api/v1/mods").await.json();
    let releases = catalogue["mods"][0]["releases"].as_array().unwrap();
    assert_eq!(releases.len(), 2);
    assert_eq!(releases[0]["version"], "1.1.0");
    assert_eq!(releases[0]["resonance"], ">=0.3, <0.5");
    assert_eq!(releases[1]["resonance"], "^0.4");
    assert_eq!(public.get(url).await.body, zip);
    let conn = database(&config);
    let encoded: String = conn
        .query_row(
            "SELECT password_hash FROM users WHERE username = 'alice'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(encoded.starts_with("$argon2id$"));
    let stale_session = alice.cookies.get("resonance_session").unwrap().clone();
    expect_http! { alice.post("/account/logout", &[]) => SEE_OTHER; }
    alice
        .cookies
        .insert("resonance_session".into(), stale_session);
    expect_http! {
        alice.get("/dashboard") => SEE_OTHER;
        alice.credentials("/account/login", "alice", "incorrect password") => UNAUTHORIZED;
        alice.credentials("/account/login", "nobody", "incorrect password") => UNAUTHORIZED;
        alice.credentials("/account/login", "ALICE", PASSWORD) => SEE_OTHER;
    }
    let token = alice.cookies.get("resonance_session").unwrap();
    conn.execute(
        "UPDATE sessions SET expires_at = 0 WHERE token_hash = ?1",
        [hash(token)],
    )
    .unwrap();
    expect_http! { alice.get("/dashboard") => SEE_OTHER; }
}

#[tokio::test]
async fn forms_require_csrf_and_responses_enforce_browser_security() {
    let (_data, _, app) = setup();
    let mut browser = Browser::new(app);
    let page = browser.get("/account/register").await;
    page.expect_text("Create an account");
    let cookie = page.header("set-cookie");
    assert!(cookie.contains("HttpOnly; SameSite=Lax"));
    assert!(cookie.contains("Secure"));
    assert_eq!(page.header("x-content-type-options"), "nosniff");
    assert!(
        page.header("content-security-policy")
            .contains("frame-ancestors 'none'")
    );
    browser
        .request(
            "POST",
            "/account/register",
            FORM,
            b"username=alice&password=correct+horse+battery+staple&csrf=fake".to_vec(),
        )
        .await
        .expect(StatusCode::FORBIDDEN);
    expect_http! {
        browser.get("/account/unknown") => NOT_FOUND;
        browser.get("/not-a-page") => NOT_FOUND;
        browser.get("/api/v1/releases/../../schema.sql/download") => NOT_FOUND;
    }
    let oversized = Request::post("/mods/new").header(header::CONTENT_LENGTH, PART_BYTES + 1);
    raw(&browser.app, oversized, StatusCode::PAYLOAD_TOO_LARGE).await;
}

type StalledBody = http_body_util::channel::Sender<axum::body::Bytes, std::io::Error>;

fn stalled_post(path: &str, content_type: &str) -> (StalledBody, Request) {
    let (sender, body) = http_body_util::channel::Channel::new(1);
    let request = Request::post(path)
        .header(header::CONTENT_TYPE, content_type)
        .body(Body::new(body))
        .unwrap();
    (sender, request)
}

#[tokio::test]
async fn stalled_mutations_are_bounded_without_blocking_public_routes() {
    let (_data, _config, app) = setup();
    let mut senders = Vec::new();
    let mut requests = Vec::new();
    for _ in 0..8 {
        let (sender, request) = stalled_post("/account/login", FORM);
        requests.push(pending(app.clone().oneshot(request)).await);
        senders.push(sender);
    }
    let mut browser = Browser::new(app);
    tokio::time::timeout(std::time::Duration::from_secs(2), async {
        for path in ["/healthz", "/", "/manifest.json", "/static/style.css"] {
            expect_http! { browser.get(path) => OK; }
        }
        expect_http! { browser.get("/download/windows-x64") => SEE_OTHER; }
        for path in ["/account/login", "/api/v1/uploads"] {
            let response = browser.post(path, &[]).await;
            response.expect(StatusCode::TOO_MANY_REQUESTS);
            assert_eq!(response.headers[header::CACHE_CONTROL], "no-store");
            if path.starts_with("/api/") {
                assert!(response.json()["error"].is_string());
            }
        }
    })
    .await
    .expect("stalled mutations blocked unrelated requests");

    // Finishing one stalled body makes room for another mutation.
    drop(senders.remove(0));
    assert_eq!(
        requests.remove(0).await.unwrap().status(),
        StatusCode::UNPROCESSABLE_ENTITY
    );
    expect_http! { browser.post("/account/login", &[]) => UNPROCESSABLE_ENTITY; }
}

#[tokio::test(start_paused = true)]
async fn stalled_form_and_json_bodies_time_out_before_entering_handlers() {
    let (_data, _config, app) = setup();
    for (path, content_type) in [
        ("/account/login", FORM),
        ("/api/v1/uploads", "application/json"),
    ] {
        let (_sender, request) = stalled_post(path, content_type);
        let response = app.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::REQUEST_TIMEOUT, "{path}");
    }
    let mut browser = Browser::new(app);
    browser.get("/account/login").await;
    expect_http! {
        browser.credentials("/account/login", "unknown", "long enough password") => UNAUTHORIZED;
    }
}

#[test]
fn cancelled_mutations_retain_capacity_until_their_work_finishes() {
    single_worker().block_on(async {
        let (_data, config, app) = setup();
        let mut browser = Browser::new(app);
        browser.get("/account/login").await;
        let release = stall_worker().await;
        let credentials = [
            ("username", "unknown"),
            ("password", "long enough password"),
        ];
        for _ in 0..8 {
            drop(pending(browser.post("/account/login", &credentials)).await);
            tokio::task::yield_now().await;
        }
        // Public requests still work; cancelled mutations must still occupy all slots.
        let health = browser.get("/healthz").await.status;
        let ninth = tokio::time::timeout(
            std::time::Duration::from_secs(1),
            browser.post("/account/login", &credentials),
        )
        .await;
        // Release the worker before asserting, so failures cannot hang runtime shutdown.
        release.await;
        assert_eq!(health, StatusCode::OK);
        ninth
            .expect("ninth mutation was queued")
            .expect(StatusCode::TOO_MANY_REQUESTS);

        // The accepted operations finish despite cancellation, then release capacity.
        let response = browser.get("/account/login").await;
        response.expect(StatusCode::OK);
        let attempts: i64 = open_db(&config)
            .unwrap()
            .query_row("SELECT MAX(attempts) FROM auth_attempts", [], |r| r.get(0))
            .unwrap();
        assert_eq!(attempts, 8);
        expect_http! { browser.post("/account/login", &credentials) => UNAUTHORIZED; }
    });
}

#[tokio::test]
async fn account_requests_have_small_body_limits_and_persistent_throttling() {
    let (_data, mut config, app) = setup();
    let mut browser = Browser::new(app);
    browser.get("/account/login").await;
    browser
        .request("POST", "/account/login", FORM, vec![b'a'; 16 * 1024 + 1])
        .await
        .expect(StatusCode::PAYLOAD_TOO_LARGE);
    for _ in 0..15 {
        expect_http! {
            browser.credentials("/account/login", "!", "irrelevant password") => BAD_REQUEST;
        }
    }
    browser.app = offline(&config);
    browser.cookies.clear();
    browser.get("/account/login").await;
    expect_http! {
        browser.credentials("/account/login", "!", "irrelevant password") => TOO_MANY_REQUESTS;
    }
    // Changing usernames or spoofing a forwarded address cannot reset the
    // independent client allowance. The first 16 attempts were already charged.
    for i in 0..44 {
        browser.client_ip = Some(format!("198.51.100.{}", i + 1));
        expect_http! {
            browser.credentials("/account/login", &format!("user{i}"), "short") => BAD_REQUEST;
        }
    }
    browser.app = offline(&config);
    for path in ["/account/login", "/account/%6cogin", "/account/%72egister"] {
        expect_http! { browser.credentials(path, "another", "short") => TOO_MANY_REQUESTS; }
    }

    // Caddy explicitly overwrites the single client-IP header; clients behind
    // that proxy must have independent counters for the same account.
    config.trusted_proxies = vec!["127.0.0.1".parse().unwrap()];
    let app = offline(&config);
    let mut attacker = Browser::new(app.clone());
    let mut victim = Browser::new(app);
    victim.client_ip = Some("198.51.100.2".into());
    victim.register("victim").await;
    attacker.get("/account/login").await;
    for value in [
        None,
        Some("invalid".into()),
        Some("198.51.100.1, 198.51.100.2".into()),
    ] {
        attacker.client_ip = value;
        for path in ["/account/login", "/account/%6cogin", "/account/%72egister"] {
            let response = attacker.credentials(path, "victim", "wrong password").await;
            response.expect(StatusCode::BAD_REQUEST);
            response.expect_text("X-Resonance-Client-IP");
            assert_eq!(response.headers[header::CACHE_CONTROL], "no-store");
        }
    }
    attacker.client_ip = Some("198.51.100.1".into());
    for _ in 0..15 {
        expect_http! { attacker.credentials("/account/login", "victim", "short") => BAD_REQUEST; }
    }
    for path in ["/account/login", "/account/%6cogin", "/account/%72egister"] {
        expect_http! { attacker.credentials(path, "victim", "short") => TOO_MANY_REQUESTS; }
    }
    victim
        .credentials("/account/login", "victim", PASSWORD)
        .await
        .expect(StatusCode::SEE_OTHER);
}

fn account_id(config: &Config, username: &str) -> i64 {
    database(config)
        .query_row(
            "SELECT id FROM users WHERE username = ?1",
            [username],
            |r| r.get(0),
        )
        .unwrap()
}
fn account_limits(config: &Config, username: &str) -> UploadLimits {
    UploadLimits::load(&database(&config), account_id(config, username)).unwrap()
}
#[tokio::test]
async fn admins_set_upload_limits_directly_and_settings_persist() {
    let (_data, config, app) = setup();
    let mut author = Browser::uploader(&app, &config, "author").await;
    let mut admin = Browser::admin(&app, &config, "maintainer").await;
    let changes = [
        ("zip_mib", "512"),
        ("expanded_mib", "2048"),
        ("quota_mib", "4096"),
    ];
    expect_http! { author.policy(&config, "author", &changes) => FORBIDDEN; }
    admin
        .policy(
            &config,
            "author",
            &[("zip_mib", "999999"), ("quota_mib", "4096")],
        )
        .await
        .expect(StatusCode::BAD_REQUEST);
    assert_eq!(
        moderation::policy(&open_db(&config).unwrap(), account_id(&config, "author"))
            .unwrap()
            .quota_mib,
        512
    );
    expect_http! { admin.policy(&config, "author", &changes) => SEE_OTHER; }
    author.app = offline(&config);
    author.get("/mods/new").await.expect_text("Maximum 512 MiB");
    assert_eq!(
        account_limits(&config, "author"),
        UploadLimits {
            zip_mib: 512,
            expanded_mib: 2048
        }
    );
    admin.limits(&config, "author", "64", "256").await;
    assert_eq!(account_limits(&config, "author"), UploadLimits::default());
}

fn large_archive(
    path: &str,
    byte: u8,
    chunks: usize,
    options: zip::write::SimpleFileOptions,
) -> tempfile::NamedTempFile {
    let mut archive = tempfile::NamedTempFile::new().unwrap();
    let mut writer = zip::ZipWriter::new(archive.as_file_mut());
    write_mod_files(&mut writer, &package("moonlit-battle", "1.0.0", "0.4"));
    writer.start_file(path, options).unwrap();
    let chunk = [byte; 64 * 1024];
    for _ in 0..chunks {
        writer.write_all(&chunk).unwrap();
    }
    writer.finish().unwrap();
    archive.flush().unwrap();
    archive
}

#[tokio::test]
async fn archives_over_64_mib_stream_only_after_approval_and_cleanup_on_failure() {
    let (_data, config, app) = setup();
    let mut author = Browser::uploader(&app, &config, "textures").await;
    let mut admin = Browser::admin(&app, &config, "maintainer").await;
    let stored =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let archive = large_archive("ui/hd-textures.ktx2", 0x5a, 1028, stored);
    let reopen = || std::fs::File::open(archive.path()).unwrap();
    assert!(archive.as_file().metadata().unwrap().len() > 64 * MIB);
    expect_http! { author.upload_from("", "1.0.0", reopen()) => PAYLOAD_TOO_LARGE; }
    config.assert_no_uploads();
    admin.limits(&config, "textures", "128", "512").await;
    let uploaded = author.upload_from("", "1.0.0", reopen()).await.ok_json();
    let mod_id = uploaded["mod_id"].as_str().unwrap();
    approve_releases(&config);
    let catalogue = author.get("/api/v1/mods").await.json();
    let release = &catalogue["mods"][0]["releases"][0];
    assert_eq!(release["size"], archive.as_file().metadata().unwrap().len());
    let path = download_path(release, &config.public_url);
    let response = raw(&app, Request::get(path), StatusCode::OK).await;
    let mut body = response.into_body();
    let mut digest = Sha256::new();
    while let Some(frame) = body.frame().await {
        if let Ok(data) = frame.unwrap().into_data() {
            digest.update(data);
        }
    }
    assert_eq!(release["sha256"], hex::encode(digest.finalize()));
    admin.limits(&config, "textures", "64", "256").await;
    expect_http! { author.upload_from(mod_id, "1.1.0", reopen()) => PAYLOAD_TOO_LARGE; }
    raw(&app, Request::get(path), StatusCode::OK).await;
}

#[test]
fn approved_limits_cover_expanded_size_and_file_counts() {
    let compressed = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .compression_level(Some(1));
    let archive = large_archive("ui/large-texture.ktx2", 0, 4097, compressed);
    let approved = UploadLimits {
        zip_mib: 128,
        expanded_mib: 512,
    };
    assert_eq!(
        validate_archive(archive.reopen().unwrap(), UploadLimits::default())
            .err()
            .unwrap()
            .0,
        StatusCode::PAYLOAD_TOO_LARGE
    );
    assert!(validate_archive(archive.reopen().unwrap(), approved).is_ok());
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    write_mod_files(&mut writer, &package("moonlit-battle", "1.0.0", "0.4"));
    for i in 0..4097 {
        writer
            .start_file(
                format!("ui/textures/{i}.ktx2"),
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
        writer.write_all(b"texture").unwrap();
    }
    let many_files = writer.finish().unwrap().into_inner();
    assert!(validate_archive(Cursor::new(&many_files), UploadLimits::default()).is_err());
    assert!(validate_archive(Cursor::new(&many_files), approved).is_ok());
}

#[tokio::test]
async fn uploads_resume_after_restart_and_enforce_part_ownership_and_order() {
    let (_data, config, app) = setup();
    let mut owner = Browser::uploader(&app, &config, "uploader").await;
    let mut other = Browser::uploader(&app, &config, "other").await;
    let zip = archive(&[("ui/texture.ktx2", &vec![0x55; PART_BYTES as usize + 50])]);
    let parts: Vec<_> = zip.chunks(PART_BYTES as usize).collect();
    let fingerprint = format!("{}{}", hash(parts[0]), hash(parts[1]));
    let id = owner
        .start_upload("", "1.0.0", zip.len() as u64, fingerprint.clone())
        .await
        .upload_id();
    let path = format!("/api/v1/uploads/{id}");
    expect_http! {
        owner.start_upload("", "1.0.0", zip.len() as u64, fingerprint) => CONFLICT;
        other.get(&path) => NOT_FOUND;
        other.post(&format!("{path}/abort"), &[]) => NOT_FOUND;
        other.part(&path,1,parts[0].to_vec()) => NOT_FOUND;
        owner.post(&format!("{path}/complete"), &[]) => BAD_REQUEST;
        owner.part(&path,2,parts[1].to_vec()) => CONFLICT;
        owner.part(&path,1,vec![0; PART_BYTES as usize]) => BAD_REQUEST;
    }
    expect_http! { owner.part(&path, 1, parts[0].to_vec()) => OK; }
    let retry = owner.part(&path, 1, parts[0].to_vec()).await.ok_json();
    assert_eq!(retry["received"], PART_BYTES);
    let archive_path = config.upload_path(&id);
    // A crash can leave bytes on disk before their receipt reaches SQLite.
    std::fs::OpenOptions::new()
        .append(true)
        .open(&archive_path)
        .unwrap()
        .write_all(b"uncommitted write")
        .unwrap();
    owner.app = offline(&config);
    let resumed = owner.get("/api/v1/uploads/active").await.json();
    assert_eq!(resumed["upload"]["id"], id.as_str());
    assert_eq!(resumed["upload"]["next_part"], 2);
    expect_http! { owner.part(&path,2,parts[1].to_vec()) => OK; }
    assert_eq!(std::fs::read(&archive_path).unwrap(), zip);
    // Recover a validation interrupted before it could publish.
    let conn = database(&config);
    conn.execute("UPDATE uploads SET status='validating' WHERE id=?1", [&id])
        .unwrap();
    owner.app = offline(&config);
    expect_http! { owner.finish(&id) => OK; }
    approve_releases(&config);
    expect_http! {
        owner.post(&format!("{path}/complete"), &[]) => OK;
        owner.post(&format!("{path}/abort"), &[]) => CONFLICT;
    }
    let catalogue = owner.get("/api/v1/mods").await.json();
    let release = &catalogue["mods"][0]["releases"][0];
    assert_eq!(release["sha256"], hash(&zip));
    assert_eq!(release["size"], zip.len());
    let url = download_path(release, &config.public_url);
    let range = Request::get(url).header(header::RANGE, "bytes=10-99");
    let response = raw(&owner.app, range, StatusCode::PARTIAL_CONTENT).await;
    assert_eq!(
        response.headers()[header::CONTENT_RANGE],
        format!("bytes 10-99/{}", zip.len())
    );
    let body = response.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(body, &zip[10..100]);
    let response = raw(&owner.app, Request::head(url), StatusCode::OK).await;
    assert_eq!(
        response.headers()[header::CONTENT_LENGTH],
        zip.len().to_string()
    );
    let body = response.into_body().collect().await.unwrap().to_bytes();
    assert!(body.is_empty());
    conn.execute("UPDATE uploads SET expires_at=0", []).unwrap();
    owner.app = offline(&config);
    assert!(archive_path.exists());
    assert_eq!(owner.get(url).await.body, zip);
}

#[tokio::test]
async fn uploads_reclaim_uncommitted_bytes_before_checking_disk_space() {
    let (_data, mut config, app) = setup();
    let mut owner = Browser::uploader(&app, &config, "owner").await;
    let zip = archive(&[("ui/layout.jsonc", b"{}")]);
    let id = owner.begin_small_upload("", "1.0.0", &zip).await;
    let path = config.upload_path(&id);
    let part_url = format!("/api/v1/uploads/{id}/parts/1");
    // Model a crash after writing a part but before committing its receipt.
    std::fs::write(&path, &zip).unwrap();
    // Force disk admission to fail without relying on changing host free space.
    config.disk_reserve_bytes = u64::MAX;
    owner.app = offline(&config);
    expect_http! { owner.request("PUT", &part_url, "", zip.clone()) => INSUFFICIENT_STORAGE; }
    assert_eq!(std::fs::metadata(&path).unwrap().len(), 0);
    let status = owner.get(&format!("/api/v1/uploads/{id}")).await.json();
    assert_eq!(status["received"], 0);
    assert_eq!(status["next_part"], 1);

    config.disk_reserve_bytes = 0;
    owner.app = offline(&config);
    expect_http! { owner.request("PUT", &part_url, "", zip.clone()) => OK; }
    assert_eq!(std::fs::read(&path).unwrap(), zip);
    expect_http! { owner.finish(&id) => OK; }
}

#[tokio::test]
async fn failed_cancelled_and_expired_uploads_leave_no_public_files() {
    let (_data, config, app) = setup();
    let mut owner = Browser::uploader(&app, &config, "uploader").await;
    for (invalid, detail) in [
        (b"not a zip".to_vec(), "valid ZIP"),
        (release_archive(b"{}", &[]), "missing field"),
        (
            archive(&[("package/content.json", b"{}")]),
            "package/content.json",
        ),
        (
            release_archive(&package("moonlit-battle", "1.0.0+build", "0.4"), &[]),
            "1.0.0+build",
        ),
        (
            release_archive(&package("moonlit-battle", "1.0.0", ">=0.5"), &[]),
            ">=0.5",
        ),
    ] {
        let failed = owner.upload("", "1.0.0", &invalid).await;
        assert_eq!(failed.bad_request(detail)["status"], "failed");
    }
    config.assert_no_uploads();
    let zip = archive(&[("ui/good.ktx2", b"texture")]);
    let id = owner.begin_small_upload("", "1.0.0", &zip).await;
    let path = format!("/api/v1/uploads/{id}");
    // A session cookie alone cannot authorize upload mutations.
    let cookie = format!("resonance_session={}", owner.cookies["resonance_session"]);
    let abort = Request::post(format!("{path}/abort")).header(header::COOKIE, cookie);
    let response = raw(&owner.app, abort, StatusCode::FORBIDDEN).await;
    assert!(
        response.headers()[header::CONTENT_TYPE]
            .to_str()
            .unwrap()
            .starts_with("application/json")
    );
    expect_http! {
        owner.part(&path, 1, vec![0; PART_BYTES as usize + 1]) => PAYLOAD_TOO_LARGE;
        owner.part(&path,1,zip.clone()) => OK;
        owner.post(&format!("{path}/abort"), &[]) => OK;
        owner.post(&format!("{path}/complete"), &[]) => BAD_REQUEST;
    }
    config.assert_no_uploads();
    let id = owner.begin_small_upload("", "1.0.0", &zip).await;
    let conn = database(&config);
    conn.execute("UPDATE uploads SET expires_at=0 WHERE id=?1", [&id])
        .unwrap();
    expect_http! { owner.request("PUT", &format!("/api/v1/uploads/{id}/parts/1"), "", zip) => GONE; }
    owner.app = offline(&config);
    config.assert_no_uploads();
    assert_eq!(
        owner.get("/api/v1/uploads/active").await.json()["upload"],
        Value::Null
    );
    owner.assert_no_mods("/manifest.json").await;
    for path in [
        "/data/website.sqlite3",
        "/uploads/example.zip",
        "/secrets/origin.key",
    ] {
        expect_http! { owner.get(path) => NOT_FOUND; }
    }
}

#[tokio::test]
async fn closed_registration_blocks_new_accounts_and_preserves_existing_login() {
    let (_data, mut config, app) = setup();
    let mut browser = Browser::account(&app, "existing").await;
    config.registration_open = false;
    browser.app = offline(&config);
    // Closing registration must not revoke current sessions.
    expect_http! {
        browser.get("/dashboard") => OK;
        browser.post("/account/logout", &[]) => SEE_OTHER;
    }
    for path in ["/", "/account/login"] {
        let response = browser.get(path).await;
        response.expect(StatusCode::OK);
        assert!(!response.text().contains("/account/register"));
    }
    // Send a valid form directly, even though no sign-up link is visible.
    let closed = |response: Reply| {
        response.expect(StatusCode::FORBIDDEN);
        response.expect_text("Account creation is currently closed.");
    };
    closed(browser.get("/account/register").await);
    closed(
        browser
            .credentials("/account/register", "new-account", PASSWORD)
            .await,
    );
    let conn = database(&config);
    assert_eq!(
        conn.query_row("SELECT count(*) FROM users", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        1
    );
    expect_http! {
        browser.credentials("/account/login", "existing", PASSWORD) => SEE_OTHER;
        browser.get("/dashboard") => OK;
    }
    // The switch can be reopened later without removing the registration flow.
    config.registration_open = true;
    browser.app = offline(&config);
    browser.register("new-account").await;
}

fn approve_uploader(config: &Config, name: &str) {
    let conn = database(&config);
    conn.execute("INSERT OR REPLACE INTO author_policy (user_id,status) SELECT id,'approved' FROM users WHERE username=?1",[name]).unwrap();
}
fn approve_releases(config: &Config) {
    database(config)
        .execute("UPDATE release_reviews SET status='approved'", [])
        .unwrap();
}
async fn set_access(
    admin: &mut Browser,
    config: &Config,
    name: &str,
    status: &str,
    quota: &str,
    daily: &str,
) {
    let response = admin
        .policy(
            config,
            name,
            &[
                ("status", status),
                ("quota_mib", quota),
                ("daily_mib", daily),
            ],
        )
        .await;
    response.expect(StatusCode::SEE_OTHER);
}
async fn review_release(admin: &mut Browser, id: &str, decision: &str) {
    let response = admin
        .post(
            &format!("/admin/releases/{id}/review"),
            &[("decision", decision), ("note", "Reviewed <details>")],
        )
        .await;
    response.expect(StatusCode::SEE_OTHER);
}
#[tokio::test]
async fn moderation_controls_accounts_reviews_downloads_suspension_and_deletion() {
    let (_data, config, app) = setup();
    let mut admin = Browser::account(&app, "admin").await;
    let mut author = Browser::account(&app, "author").await;
    let mut other = Browser::account(&app, "other").await;
    let mut public = Browser::new(app);
    set_admin(&config, "admin", true).unwrap();
    let zip = archive(&[("ui/layout.jsonc", br#"{"colour":"blue"}"#)]);
    expect_http! {
        author.upload("", "1.0.0", &zip) => FORBIDDEN;
        author.get("/mods/new") => FORBIDDEN;
    }
    author
        .post(
            "/account/upload-access",
            &[("reason", "Original interface textures <script>")],
        )
        .await
        .expect(StatusCode::SEE_OTHER);
    expect_http! {
        author.post("/account/upload-access", &[("reason", "Another request")]) => CONFLICT;
        author.get("/admin") => FORBIDDEN;
    }
    let author_path = format!("/admin/accounts/{}", account_id(&config, "author"));
    let fields = [
        ("status", "approved"),
        ("quota_mib", "512"),
        ("daily_mib", "2048"),
        ("zip_mib", "64"),
        ("expanded_mib", "256"),
    ];
    expect_http! { author.post(&author_path, &fields) => FORBIDDEN; }
    admin
        .request(
            "POST",
            &author_path,
            FORM,
            b"csrf=bad&status=approved&quota_mib=512&daily_mib=2048&zip_mib=64&expanded_mib=256"
                .to_vec(),
        )
        .await
        .expect(StatusCode::FORBIDDEN);
    set_access(&mut admin, &config, "author", "approved", "512", "2048").await;
    let uploaded = author.upload("", "1.0.0", &zip).await.ok_json();
    let id = uploaded["id"].as_str().unwrap();
    let mod_id = uploaded["mod_id"].as_str().unwrap();
    let download = format!("/api/v1/releases/{id}/download");
    let page = format!("/mods/{mod_id}");
    for browser in [&mut public, &mut author] {
        expect_http! { browser.get(&download) => NOT_FOUND; }
    }
    expect_http! {
        public.request("HEAD", &download, "", vec![]) => NOT_FOUND;
        public.get(&page) => NOT_FOUND;
        author.get(&page) => OK;
    }
    public.assert_no_mods("/manifest.json").await;
    expect_http! {
        author.post(&format!("/mods/{mod_id}/visibility"), &[("published", "true")]) => SEE_OTHER;
        public.get(&download) => NOT_FOUND;
    }
    let private = format!("/admin/releases/{id}/download");
    expect_http! { other.get(&private) => FORBIDDEN; }
    assert_eq!(admin.get(&private).await.body, zip);
    let review = format!("/admin/releases/{id}/review");
    expect_http! { author.post(&review, &[("decision", "approve"), ("note", "")]) => FORBIDDEN; }
    let admin_page = admin.get("/admin").await;
    admin_page.expect(StatusCode::OK);
    admin_page.expect_text("&lt;script&gt;");
    review_release(&mut admin, id, "approve").await;
    assert_eq!(public.get(&download).await.body, zip);
    expect_http! { admin.post(&review, &[("decision", "approve"), ("note", "")]) => CONFLICT; }
    let update = release_archive(&package("moonlit-battle", "1.1.0", "0.4"), &[]);
    let next_id = author.upload(mod_id, "1.1.0", &update).await.upload_id();
    let pending = public.get("/manifest.json").await.ok_json();
    assert_eq!(pending["mods"][0]["releases"].as_array().unwrap().len(), 1);
    expect_http! { public.get(&format!("/api/v1/releases/{next_id}/download")) => NOT_FOUND; }
    // Suspending an author stops an in-flight upload and hides earlier approved releases.
    let active_id = author.begin_small_upload(mod_id, "1.2.0", &zip).await;
    set_access(&mut admin, &config, "author", "suspended", "512", "2048").await;
    let active = format!("/api/v1/uploads/{active_id}");
    expect_http! { author.part(&active, 1, zip.clone()) => FORBIDDEN; }
    assert!(!config.upload_path(&active_id).exists());
    expect_http! {
        public.get(&download) => NOT_FOUND;
        public.get(&page) => NOT_FOUND;
        author.get("/dashboard") => OK;
    }
    set_access(&mut admin, &config, "author", "approved", "512", "2048").await;
    expect_http! { public.get(&download) => OK; }
    review_release(&mut admin, &next_id, "reject").await;
    assert!(!config.upload_path(&next_id).exists());
    expect_http! { admin.get(&format!("/admin/releases/{next_id}/download")) => NOT_FOUND; }
    author
        .get(&page)
        .await
        .expect_text("Reviewed &lt;details&gt;");
    let deletion = format!("/admin/mods/{mod_id}/delete");
    expect_http! {
        author.post(&deletion, &[("confirm", "delete")]) => FORBIDDEN;
        admin.post(&deletion, &[("confirm", "wrong")]) => BAD_REQUEST;
        admin.post(&deletion, &[("confirm", "delete")]) => SEE_OTHER;
        public.get(&download) => NOT_FOUND;
        author.get(&page) => NOT_FOUND;
    }
    let conn = database(&config);
    assert_eq!(
        moderation::policy(&conn, account_id(&config, "author"))
            .unwrap()
            .used,
        0
    );
    config.assert_no_uploads();
    // Roles take effect for existing sessions; the final admin cannot be removed.
    let self_role = format!("/admin/accounts/{}/role", account_id(&config, "admin"));
    expect_http! { admin.post(&self_role, &[("admin", "false")]) => BAD_REQUEST; }
    let other_role = format!("/admin/accounts/{}/role", account_id(&config, "other"));
    expect_http! {
        author.post(&other_role, &[("admin", "true")]) => FORBIDDEN;
        admin.post(&other_role, &[("admin", "true")]) => SEE_OTHER;
        other.get("/admin") => OK;
        other.post(&self_role, &[("admin", "false")]) => SEE_OTHER;
        admin.get("/admin") => FORBIDDEN;
        other.post(&other_role, &[("admin", "false")]) => BAD_REQUEST;
    }
    assert!(set_admin(&config, "other", false).is_err());
}

#[tokio::test]
async fn release_approval_allows_reduced_quota_but_requires_upload_access() {
    let (_data, config, app) = setup();
    let mut owner = Browser::account(&app, "owner").await;
    let mut admin = Browser::admin(&app, &config, "admin").await;
    let mut public = Browser::new(app);
    set_access(&mut admin, &config, "owner", "approved", "3", "2048").await;
    let zip = archive(&[("ui/texture.ktx2", &vec![0; 2 * MIB as usize])]);
    let id = owner.upload("", "1.0.0", &zip).await.upload_id();
    let review_url = format!("/admin/releases/{id}/review");
    let download_url = format!("/api/v1/releases/{id}/download");

    set_access(&mut admin, &config, "owner", "suspended", "1", "2048").await;
    expect_http! {
        admin.post(&review_url, &[("decision", "approve"), ("note", "")]) => FORBIDDEN;
        public.get(&download_url) => NOT_FOUND;
    }
    set_access(&mut admin, &config, "owner", "approved", "1", "2048").await;
    review_release(&mut admin, &id, "approve").await;
    assert_eq!(public.get(&download_url).await.body, zip);
    expect_http! { owner.upload("", "1.0.0", &zip) => PAYLOAD_TOO_LARGE; }
}

#[tokio::test]
async fn quotas_disk_reservations_rates_and_cleanup_bound_storage() {
    let (_data, mut config, app) = setup();
    let mut owner = Browser::account(&app, "owner").await;
    let mut admin = Browser::admin(&app, &config, "admin").await;
    set_access(&mut admin, &config, "owner", "approved", "3", "16").await;
    let reserved_id = owner
        .start_upload("", "1.0.0", 2 * MIB, "a".repeat(128))
        .await
        .upload_id();
    set_access(&mut admin, &config, "owner", "approved", "1", "16").await;
    let page = owner.get("/mods/new").await;
    page.expect(StatusCode::OK);
    page.expect_text("cancel an unfinished upload");
    expect_http! {
        owner.post(&format!("/api/v1/uploads/{reserved_id}/complete"), &[]) => PAYLOAD_TOO_LARGE;
        owner.post(&format!("/api/v1/uploads/{reserved_id}/abort"), &[]) => OK;
    }
    let id = account_id(&config, "owner");
    let conn = database(&config);
    assert_eq!(moderation::policy(&conn, id).unwrap().used, 0);
    let fingerprint = "a".repeat(128);
    expect_http! {
        owner.start_upload("", "1.0.0", MIB + 1, fingerprint.clone()) => PAYLOAD_TOO_LARGE;
    }
    let upload = owner
        .start_upload("", "1.0.0", MIB, fingerprint.clone())
        .await
        .upload_id();
    let path = format!("/api/v1/uploads/{upload}");
    assert_eq!(moderation::policy(&conn, id).unwrap().used, MIB);
    // Invalid bodies still consume bandwidth allowance, and restart does not reset it.
    for _ in 0..2 {
        expect_http! { owner.part(&path, 1, vec![0]) => BAD_REQUEST; }
    }
    owner.app = offline(&config);
    expect_http! { owner.part(&path, 1, vec![0]) => TOO_MANY_REQUESTS; }
    conn.execute("UPDATE uploads SET expires_at=0", []).unwrap();
    uploads::cleanup(&config, &conn).unwrap();
    assert_eq!(moderation::policy(&conn, id).unwrap().used, 0);
    config.assert_no_uploads();
    config.disk_reserve_bytes = u64::MAX;
    owner.app = offline(&config);
    expect_http! { owner.start_upload("", "1.0.0", 1, fingerprint.clone()) => INSUFFICIENT_STORAGE; }
    config.assert_no_uploads();
    config.disk_reserve_bytes = 0;
    owner.app = offline(&config);
    conn.execute("DELETE FROM upload_rates", []).unwrap();
    for _ in 0..20 {
        expect_http! {
            owner.start_upload("", "1.0.0", MIB + 1, fingerprint.clone()) => PAYLOAD_TOO_LARGE;
        }
    }
    expect_http! { owner.start_upload("", "1.0.0", 1, fingerprint.clone()) => TOO_MANY_REQUESTS; }
    conn.execute("DELETE FROM upload_rates", []).unwrap();
    // Pending, hidden, approved and older versions all consume the same quota.
    let zip = archive(&[("scripts/large.sym", &vec![b' '; 700_000])]);
    let release = owner.upload("", "1.0.0", &zip).await.ok_json();
    let mod_id = release["mod_id"].as_str().unwrap();
    assert_eq!(
        moderation::policy(&conn, id).unwrap().used,
        zip.len() as u64
    );
    expect_http! { owner.upload(mod_id, "1.1.0", &zip) => PAYLOAD_TOO_LARGE; }
    review_release(&mut admin, release["id"].as_str().unwrap(), "approve").await;
    owner
        .post(
            &format!("/mods/{mod_id}/visibility"),
            &[("published", "false")],
        )
        .await;
    expect_http! { owner.upload(mod_id, "1.1.0", &zip) => PAYLOAD_TOO_LARGE; }
    review_release(&mut admin, release["id"].as_str().unwrap(), "reject").await;
    assert_eq!(moderation::policy(&conn, id).unwrap().used, 0);
}

#[tokio::test]
async fn upload_start_expires_only_author_files_after_access_and_rate_checks() {
    let (_data, config, app) = setup();
    let mut owner = Browser::new(app);
    owner.register("owner").await;
    let owner_id = account_id(&config, "owner");
    let conn = database(&config);
    conn.execute(
        "INSERT INTO users (username,password_hash) VALUES ('other','unused')",
        [],
    )
    .unwrap();
    let other_id = conn.last_insert_rowid();
    for (id, user) in [("expired-owner", owner_id), ("expired-other", other_id)] {
        conn.execute(
            "INSERT INTO uploads (id,owner_id,mod_id,metadata,size,fingerprint,expires_at) VALUES (?1,?2,'unused','{}',?3,'unused',0)",
            params![id, user, (2 * MIB) as i64],
        ).unwrap();
        std::fs::write(
            config.data.join("uploads").join(format!("{id}.zip")),
            b"old",
        )
        .unwrap();
    }
    conn.execute(
        "INSERT INTO file_deletions VALUES ('queued-other.zip',?1,3)",
        [other_id],
    )
    .unwrap();
    std::fs::write(config.data.join("uploads/queued-other.zip"), b"old").unwrap();
    let orphan = std::fs::File::create(config.data.join("uploads/orphan.zip")).unwrap();
    orphan
        .set_times(std::fs::FileTimes::new().set_modified(UNIX_EPOCH))
        .unwrap();
    let expired = config.data.join("uploads/expired-owner.zip");

    expect_http! { owner.start_upload("", "1.0.0", MIB, "a".repeat(128)) => FORBIDDEN; }
    assert!(expired.exists());
    approve_uploader(&config, "owner");
    conn.execute(
        "UPDATE author_policy SET quota_mib=1 WHERE user_id=?1",
        [owner_id],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO upload_rates VALUES (?1,'starts',20,?2)",
        params![owner_id, now() + 3600],
    )
    .unwrap();
    expect_http! { owner.start_upload("", "1.0.0", MIB, "a".repeat(128)) => TOO_MANY_REQUESTS; }
    assert!(expired.exists());
    conn.execute("DELETE FROM upload_rates WHERE user_id=?1", [owner_id])
        .unwrap();

    // Expiration frees the author's reservation even after their quota was lowered.
    expect_http! { owner.start_upload("", "1.0.0", MIB, "a".repeat(128)) => OK; }
    assert!(!expired.exists());
    assert_eq!(moderation::policy(&conn, owner_id).unwrap().used, MIB);
    for file in ["expired-other.zip", "queued-other.zip", "orphan.zip"] {
        assert!(
            config.data.join("uploads").join(file).exists(),
            "removed {file}"
        );
    }
    assert_eq!(
        moderation::policy(&conn, other_id).unwrap().used,
        2 * MIB + 3
    );
}

#[tokio::test]
async fn pending_metadata_and_concurrent_uploads_cannot_bypass_review_or_quota() {
    let (_data, config, app) = setup();
    let mut owner = Browser::account(&app, "owner").await;
    let mut admin = Browser::admin(&app, &config, "admin").await;
    let mut public = Browser::new(app);
    set_access(&mut admin, &config, "owner", "approved", "1", "2048").await;
    let mut second = owner.clone();
    let fp = "a".repeat(128);
    let (a, b) = tokio::join!(
        owner.start_upload("", "1.0.0", 700_000, fp.clone()),
        second.start_upload("", "1.0.0", 700_000, fp)
    );
    let (active, denied) = if a.status == StatusCode::OK {
        (a, b)
    } else {
        (b, a)
    };
    denied.expect(StatusCode::PAYLOAD_TOO_LARGE);
    let active = active.upload_id();
    expect_http! { owner.post(&format!("/api/v1/uploads/{active}/abort"), &[]) => OK; }
    let zip = archive(&[("game/settings.jsonc", b"{}")]);
    let first = owner.upload("", "1.0.0", &zip).await.ok_json();
    let id = first["id"].as_str().unwrap();
    let mod_id = first["mod_id"].as_str().unwrap();
    review_release(&mut admin, id, "approve").await;
    // Upgrade a catalogue that predates manifest validation.
    let conn = open_db(&config).unwrap();
    conn.execute_batch("DROP TABLE release_requirements; DROP TABLE mod_names;")
        .unwrap();
    owner.app = offline(&config);
    let mut metadata = first["metadata"].clone();
    metadata["mod_id"] = json!(mod_id);
    metadata["title"] = json!("Unreviewed replacement");
    metadata["version"] = json!("1.1.0");
    let zip = release_archive(&package("moonlit-battle", "1.1.0", "0.4"), &[]);
    let next_id = owner
        .post_metadata(metadata, zip.len() as u64, hash(&zip).repeat(2))
        .await
        .upload_id();
    expect_http! {
        owner.request("PUT", &format!("/api/v1/uploads/{next_id}/parts/1"), "", zip) => OK;
        owner.finish(&next_id) => OK;
    }
    let before = public.get("/manifest.json").await.json();
    assert_eq!(before["mods"][0]["title"], "Moonlit battle");
    assert!(before["mods"][0]["name"].is_null());
    assert_eq!(before["mods"][0]["releases"][0]["version"], "1.0.0");
    assert!(before["mods"][0]["releases"][0]["resonance"].is_null());
    assert_eq!(before["mods"][0]["releases"][0]["review_note"], "");
    public
        .get("/mods?q=moonlit-battle")
        .await
        .expect_text("No mods found");
    review_release(&mut admin, &next_id, "approve").await;
    let approved = public.get("/manifest.json").await.json();
    assert_eq!(approved["mods"][0]["title"], "Unreviewed replacement");
    assert_eq!(approved["mods"][0]["name"], "moonlit-battle");
    review_release(&mut admin, &next_id, "reject").await;
    let rejected = public.get("/manifest.json").await.json();
    assert_eq!(rejected["mods"][0]["title"], "Moonlit battle");
    assert!(rejected["mods"][0]["name"].is_null());
    // A missing review models a database created before moderation existed.
    conn.execute("DELETE FROM release_reviews WHERE release_id=?1", [id])
        .unwrap();
    owner.app = offline(&config);
    expect_http! { owner.get(&format!("/api/v1/releases/{id}/download")) => NOT_FOUND; }
    assert!(config.upload_path(id).exists());
}

#[test]
fn cleanup_recovers_orphans_and_retries_failed_file_deletions() {
    let (_data, config, _app) = setup();
    let conn = database(&config);
    conn.execute(
        "INSERT INTO users (username,password_hash) VALUES ('owner','unused')",
        [],
    )
    .unwrap();
    let id = account_id(&config, "owner");
    // A filesystem failure keeps the deletion queued and included in the quota.
    let stuck = config.data.join("uploads/stuck.zip");
    std::fs::create_dir(&stuck).unwrap();
    conn.execute(
        "INSERT INTO uploads (id,owner_id,mod_id,metadata,size,fingerprint,expires_at) VALUES ('stuck',?1,'mod','{}',1024,'unused',0)",
        [id],
    )
    .unwrap();
    // Expiry queues the failure without preventing startup or later cleanups.
    let _app = offline(&config);
    uploads::cleanup(&config, &conn).unwrap();
    assert_eq!(
        conn.query_row("SELECT COUNT(*) FROM uploads WHERE id='stuck'", [], |r| r
            .get::<_, i64>(
            0
        ))
        .unwrap(),
        0
    );
    assert_eq!(moderation::policy(&conn, id).unwrap().used, 1024);
    std::fs::remove_dir(&stuck).unwrap();
    std::fs::write(&stuck, b"old upload").unwrap();
    moderation::collect_files(&config, &conn, None).unwrap();
    assert!(!stuck.exists());
    assert_eq!(moderation::policy(&conn, id).unwrap().used, 0);
    let orphan = config.data.join("uploads/orphan.zip");
    let f = std::fs::File::create(&orphan).unwrap();
    f.set_times(std::fs::FileTimes::new().set_modified(UNIX_EPOCH))
        .unwrap();
    let fresh = config.data.join("uploads/fresh.zip");
    std::fs::write(&fresh, b"new upload").unwrap();
    uploads::cleanup(&config, &conn).unwrap();
    assert!(!orphan.exists());
    assert!(fresh.exists());
    // Every outstanding reservation counts toward server-wide disk admission.
    conn.execute("INSERT INTO uploads (id,owner_id,mod_id,metadata,size,fingerprint,expires_at) VALUES ('reserved',?1,'mod','{}',9223372036854775807,'unused',?2)",params![id,now()+3600]).unwrap();
    assert_eq!(
        moderation::disk_space(&config, &conn, 1).unwrap_err().0,
        StatusCode::INSUFFICIENT_STORAGE
    );
}

#[tokio::test]
async fn admin_bootstrap_works_with_registration_closed_without_overwriting_accounts() {
    let (_data, mut config, _app) = setup();
    config.registration_open = false;
    assert!(create_admin(&config, "owner", "short").is_err());
    assert!(create_admin(&config, "bad/name", PASSWORD).is_err());
    // The CLI and server count UTF-8 bytes, so a valid password can have fewer
    // than ten characters. The rendered login form must accept it too.
    let password = "é".repeat(5);
    create_admin(&config, "Owner", &password).unwrap();
    assert!(create_admin(&config, "owner", "another valid password").is_err());
    assert_eq!(
        list_accounts(&config).unwrap(),
        vec![("owner".into(), true)]
    );
    let app = offline(&config);
    let mut owner = Browser::new(app);
    let login = owner.get("/account/login").await.text();
    let password_input = login
        .split('<')
        .find(|tag| tag.starts_with("input type=\"password\""))
        .unwrap()
        .split('>')
        .next()
        .unwrap();
    assert!(!password_input.contains("minlength="));
    expect_http! {
        owner.credentials("/account/login", "owner", &password) => SEE_OTHER;
        owner.get("/admin") => OK;
        owner.get("/account/register") => FORBIDDEN;
    }
}
