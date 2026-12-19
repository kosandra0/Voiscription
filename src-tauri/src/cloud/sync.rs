//! Sending and fetching. A round first takes what changed in the account since the last round, then sends what
//! changed here. The newer change wins; deletions travel as marks (`deleted_at`).

use std::sync::atomic::{AtomicBool, Ordering};

use reqwest::Method;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{json, Value};

use super::local::{self, Bundle, Change, Recording, Segment, Transcript, Translation, Usage};
use super::Api;
use crate::error::{AppError, AppResult};
use crate::storage::db::now_iso;
use crate::storage::learned::{self, Learned};
use crate::storage::Db;

/// Rows of one request. The service answers with 1000 at most.
const PAGE: usize = 1000;
const TRANSCRIPT_PAGE: usize = 200;
/// Ids in one address.
const IDS: usize = 50;
/// How far back a round looks again, for rows that were saved while the last one ran.
const OVERLAP_SECS: i64 = 120;
const CURSOR_KEY: &str = "cloud_cursor";

/// Who is syncing.
#[derive(Clone, Copy)]
pub struct Me<'a> {
    pub api: &'a Api,
    pub token: &'a str,
    pub user: &'a str,
}

/// Up to which server time each table has been read.
#[derive(Serialize, Deserialize, Default, Debug, Clone)]
struct Cursor {
    transcripts: Option<String>,
    usage: Option<String>,
}

/// What an account holds, for the question which data to keep.
#[derive(Serialize, Deserialize, Default, Debug, Clone, PartialEq)]
pub struct Summary {
    pub transcripts: i64,
    pub recordings: i64,
    pub translations: i64,
    pub words: i64,
    pub newest: Option<String>,
    pub settings: bool,
}

impl Summary {
    pub fn is_empty(&self) -> bool {
        self.transcripts == 0 && self.recordings == 0 && self.words == 0 && !self.settings
    }
}

#[derive(Debug, Default, PartialEq)]
pub struct Outcome {
    /// Transcripts that are different on this PC now.
    pub received: usize,
    pub sent: usize,
    /// Too large for the account, and left on this PC only.
    pub too_large: usize,
}

/// Only characters an id is made of may go into an address.
fn safe_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn list(ids: &[&str]) -> String {
    let quoted: Vec<String> = ids.iter().filter(|i| safe_id(i)).map(|i| format!("\"{i}\"")).collect();
    format!("in.({})", quoted.join(","))
}

fn query(path: &str, pairs: &[(&str, &str)]) -> String {
    let mut q = url::form_urlencoded::Serializer::new(String::new());
    for (k, v) in pairs {
        q.append_pair(k, v);
    }
    format!("/rest/v1/{path}?{}", q.finish())
}

async fn rows(me: Me<'_>, table: &str, pairs: &[(&str, &str)]) -> AppResult<Vec<Value>> {
    let req = me.api.request(Method::GET, &query(table, pairs), Some(me.token));
    match me.api.send(req).await? {
        Value::Array(a) => Ok(a),
        _ => Err(AppError::Cloud("The account service sent an unexpected answer.".into())),
    }
}

/// Every row, page by page.
async fn all_rows(me: Me<'_>, table: &str, pairs: &[(&str, &str)], page: usize) -> AppResult<Vec<Value>> {
    let mut out = Vec::new();
    loop {
        let (limit, offset) = (page.to_string(), out.len().to_string());
        let mut q = pairs.to_vec();
        q.push(("limit", &limit));
        q.push(("offset", &offset));
        let mut got = rows(me, table, &q).await?;
        let last = got.len() < page;
        out.append(&mut got);
        if last {
            return Ok(out);
        }
    }
}

fn typed<T: DeserializeOwned>(rows: Vec<Value>) -> AppResult<Vec<T>> {
    rows.into_iter()
        .map(|r| {
            serde_json::from_value(r)
                .map_err(|_| AppError::Cloud("The account holds a row this version cannot read.".into()))
        })
        .collect()
}

async fn write(me: Me<'_>, method: Method, path: &str, body: Option<&Value>, prefer: &str) -> AppResult<()> {
    let mut req = me.api.request(method, path, Some(me.token)).header("Prefer", prefer);
    if let Some(body) = body {
        req = req.json(body);
    }
    me.api.send(req).await.map(|_| ())
}

async fn upsert(me: Me<'_>, table: &str, key: &str, rows: Vec<Value>) -> AppResult<()> {
    if rows.is_empty() {
        return Ok(());
    }
    let path = query(table, &[("on_conflict", key)]);
    write(me, Method::POST, &path, Some(&Value::Array(rows)), "resolution=merge-duplicates,return=minimal").await
}

async fn patch(me: Me<'_>, table: &str, ids: &[&str], body: Value) -> AppResult<()> {
    let path = query(table, &[("id", &list(ids))]);
    write(me, Method::PATCH, &path, Some(&body), "return=minimal").await
}

async fn remove(me: Me<'_>, table: &str, column: &str, ids: &[&str]) -> AppResult<()> {
    let path = query(table, &[(column, &list(ids))]);
    write(me, Method::DELETE, &path, None, "return=minimal").await
}

/// A row with the owner's id added.
static CLOUD_HAS_DEVICE: AtomicBool = AtomicBool::new(true);

fn without_device(rows: &mut [Value]) {
    for r in rows {
        if let Some(o) = r.as_object_mut() {
            o.remove("device");
        }
    }
}

fn owned<T: Serialize>(me: Me<'_>, row: &T) -> AppResult<Value> {
    let mut v = serde_json::to_value(row)?;
    v["user_id"] = json!(me.user);
    Ok(v)
}

fn since(cursor: &Option<String>) -> Option<String> {
    let t = chrono::DateTime::parse_from_rfc3339(cursor.as_deref()?).ok()?;
    Some(format!("gte.{}", (t.with_timezone(&chrono::Utc) - chrono::Duration::seconds(OVERLAP_SECS)).to_rfc3339()))
}

fn latest(rows: &[Value], before: &Option<String>) -> Option<String> {
    let parsed = |s: &str| chrono::DateTime::parse_from_rfc3339(s).ok();
    let mut best = before.clone();
    for s in rows.iter().filter_map(|r| r["synced_at"].as_str()) {
        if best.as_deref().and_then(parsed).map_or(true, |b| parsed(s).is_some_and(|t| t > b)) {
            best = Some(s.to_string());
        }
    }
    best
}

/// The transcripts of the account with their segments and translations.
async fn bundles(me: Me<'_>, transcripts: Vec<Transcript>) -> AppResult<Vec<Bundle>> {
    let live: Vec<&str> = transcripts.iter().filter(|t| t.deleted_at.is_none()).map(|t| t.id.as_str()).collect();
    let mut segments: Vec<Segment> = Vec::new();
    let mut translations: Vec<Translation> = Vec::new();
    for ids in live.chunks(IDS) {
        let wanted = list(ids);
        let q =
            [("select", "*"), ("transcript_id", wanted.as_str()), ("order", "transcript_id.asc,sequence.asc,id.asc")];
        segments.extend(typed::<Segment>(all_rows(me, "transcript_segments", &q, PAGE).await?)?);
        let q = [("select", "*"), ("transcript_id", wanted.as_str()), ("order", "transcript_id.asc,language.asc")];
        translations.extend(typed::<Translation>(all_rows(me, "transcript_translations", &q, PAGE).await?)?);
    }
    Ok(transcripts
        .into_iter()
        .map(|transcript| {
            let id = transcript.id.clone();
            Bundle {
                transcript,
                segments: segments.iter().filter(|s| s.transcript_id == id).cloned().collect(),
                translations: translations.iter().filter(|x| x.transcript_id == id).cloned().collect(),
            }
        })
        .collect())
}

/// Takes what changed in the account and writes it here.
pub async fn pull(me: Me<'_>, db: &Db) -> AppResult<usize> {
    let mut cursor: Cursor = local::get_value(db, CURSOR_KEY)?.unwrap_or_default();
    let mut received = 0;

    let from = since(&cursor.transcripts);
    let mut offset = 0;
    let mut seen = cursor.transcripts.clone();
    loop {
        let (limit, start) = (TRANSCRIPT_PAGE.to_string(), offset.to_string());
        let mut q = vec![("select", "*"), ("order", "synced_at.asc,id.asc"), ("limit", &limit), ("offset", &start)];
        match &from {
            Some(from) => q.push(("synced_at", from)),
            // A first round has nothing to delete.
            None => q.push(("deleted_at", "is.null")),
        }
        let page = rows(me, "transcripts", &q).await?;
        let count = page.len();
        seen = latest(&page, &seen);
        let page = bundles(me, typed(page)?).await?;
        received += local::apply(db, &page)?;
        offset += count;
        if count < TRANSCRIPT_PAGE {
            break;
        }
    }
    cursor.transcripts = seen;

    let device = local::device_id(db)?;
    let other = format!("neq.{device}");
    let from = since(&cursor.usage);
    let mut q =
        vec![("select", "*"), ("device_id", other.as_str()), ("order", "synced_at.asc,device_id.asc,local_id.asc")];
    if let Some(from) = &from {
        q.push(("synced_at", from));
    }
    let usage = all_rows(me, "usage", &q, PAGE).await?;
    cursor.usage = latest(&usage, &cursor.usage);
    local::apply_usage(db, &typed::<Usage>(usage)?)?;

    local::set_value(db, CURSOR_KEY, &cursor)?;
    Ok(received)
}

/// Forgets what has been read, so that the next round takes everything again.
pub fn reset_cursor(db: &Db) -> AppResult<()> {
    learned::forget_agreed(db)?;
    local::remove_value(db, CURSOR_KEY)
}

fn of_kind<'a>(changes: &'a [Change], kind: &'a str) -> impl Iterator<Item = &'a Change> {
    changes.iter().filter(move |c| c.kind == kind)
}

fn newest_at(changes: &[&Change]) -> String {
    changes.iter().map(|c| c.at.clone()).max().unwrap_or_else(now_iso)
}

async fn push_transcripts(me: Me<'_>, db: &Db, changes: &[Change], out: &mut Outcome) -> AppResult<()> {
    let mut gone: Vec<&Change> = Vec::new();
    let mut live: Vec<(Bundle, i64)> = Vec::new();
    let mut size = 0;
    let all: Vec<&Change> = of_kind(changes, "transcript").collect();
    for (n, change) in all.iter().enumerate() {
        match local::bundle(db, &change.id)? {
            None => gone.push(change),
            Some(b) if !b.fits() => {
                out.too_large += 1;
                local::done(db, &[change.seq])?;
            }
            Some(mut b) => {
                // The change may be one that does not touch the row's own time, such as a new translation.
                if change.at > b.transcript.updated_at {
                    b.transcript.updated_at.clone_from(&change.at);
                }
                size += b.transcript.original_text.len()
                    + b.transcript.enhanced_text.as_deref().map_or(0, str::len)
                    + b.segments.iter().map(|s| s.text.len()).sum::<usize>()
                    + b.translations.iter().map(|x| x.text.len() + x.source_text.len()).sum::<usize>();
                live.push((b, change.seq));
            }
        }
        // Sent in pieces, so that a large library never becomes one huge request.
        if live.len() >= IDS || size > 2_000_000 || (n + 1 == all.len() && !live.is_empty()) {
            send_bundles(me, db, &live, out).await?;
            live.clear();
            size = 0;
        }
    }
    if !live.is_empty() {
        send_bundles(me, db, &live, out).await?;
    }
    for part in gone.chunks(IDS) {
        let ids: Vec<&str> = part.iter().map(|c| c.id.as_str()).collect();
        let at = newest_at(part);
        let mark =
            json!({ "deleted_at": at, "updated_at": at, "title": "", "original_text": "", "enhanced_text": null });
        patch(me, "transcripts", &ids, mark).await?;
        remove(me, "transcript_segments", "transcript_id", &ids).await?;
        remove(me, "transcript_translations", "transcript_id", &ids).await?;
        local::done(db, &part.iter().map(|c| c.seq).collect::<Vec<_>>())?;
        out.sent += part.len();
    }
    Ok(())
}

async fn send_bundles(me: Me<'_>, db: &Db, part: &[(Bundle, i64)], out: &mut Outcome) -> AppResult<()> {
    let ids: Vec<&str> = part.iter().map(|(b, _)| b.transcript.id.as_str()).collect();
    remove(me, "transcript_segments", "transcript_id", &ids).await?;
    remove(me, "transcript_translations", "transcript_id", &ids).await?;
    let mut transcripts = part.iter().map(|(b, _)| owned(me, &b.transcript)).collect::<AppResult<Vec<_>>>()?;
    // The account may not have the `device` column yet (it came with Android). Then the transcripts go without it,
    // and the next start of the app tries again.
    if !CLOUD_HAS_DEVICE.load(Ordering::Relaxed) {
        without_device(&mut transcripts);
    }
    match upsert(me, "transcripts", "user_id,id", transcripts.clone()).await {
        Err(e) if CLOUD_HAS_DEVICE.load(Ordering::Relaxed) && e.to_string().contains("device") => {
            tracing::info!("cloud: transcripts have no device column yet; sending without it");
            CLOUD_HAS_DEVICE.store(false, Ordering::Relaxed);
            without_device(&mut transcripts);
            upsert(me, "transcripts", "user_id,id", transcripts).await?;
        }
        other => other?,
    }
    let segments = part.iter().flat_map(|(b, _)| &b.segments).map(|s| owned(me, s)).collect::<AppResult<Vec<_>>>()?;
    for chunk in segments.chunks(PAGE) {
        upsert(me, "transcript_segments", "user_id,id", chunk.to_vec()).await?;
    }
    let translations =
        part.iter().flat_map(|(b, _)| &b.translations).map(|x| owned(me, x)).collect::<AppResult<Vec<_>>>()?;
    upsert(me, "transcript_translations", "user_id,transcript_id,language", translations).await?;
    // Written again last, so that another PC reading in between takes these transcripts once more.
    patch(me, "transcripts", &ids, json!({ "synced_at": "1970-01-01T00:00:00Z" })).await?;
    local::done(db, &part.iter().map(|(_, seq)| *seq).collect::<Vec<_>>())?;
    out.sent += part.len();
    Ok(())
}

async fn push_recordings(me: Me<'_>, db: &Db, changes: &[Change], out: &mut Outcome) -> AppResult<()> {
    let mut live: Vec<(Recording, i64)> = Vec::new();
    let mut gone: Vec<&Change> = Vec::new();
    for change in of_kind(changes, "recording") {
        match local::recording(db, &change.id)? {
            Some(mut r) => {
                if change.at > r.updated_at {
                    r.updated_at.clone_from(&change.at);
                }
                live.push((r, change.seq));
            }
            None => gone.push(change),
        }
    }
    for part in live.chunks(IDS * 4) {
        let mut body = part.iter().map(|(r, _)| owned(me, r)).collect::<AppResult<Vec<_>>>()?;
        body.iter_mut().for_each(|v| v["deleted_at"] = Value::Null);
        upsert(me, "recordings", "user_id,id", body).await?;
        local::done(db, &part.iter().map(|(_, seq)| *seq).collect::<Vec<_>>())?;
        out.sent += part.len();
    }
    for part in gone.chunks(IDS) {
        let ids: Vec<&str> = part.iter().map(|c| c.id.as_str()).collect();
        let at = newest_at(part);
        patch(me, "recordings", &ids, json!({ "deleted_at": at, "updated_at": at, "title": "" })).await?;
        local::done(db, &part.iter().map(|c| c.seq).collect::<Vec<_>>())?;
        out.sent += part.len();
    }
    Ok(())
}

async fn push_usage(me: Me<'_>, db: &Db, changes: &[Change], out: &mut Outcome) -> AppResult<()> {
    let device = local::device_id(db)?;
    let mut live: Vec<(Usage, i64)> = Vec::new();
    let mut gone: Vec<&Change> = Vec::new();
    for change in of_kind(changes, "usage") {
        let row = match change.id.parse::<i64>() {
            Ok(id) => local::usage_row(db, &device, id)?,
            Err(_) => None,
        };
        match row {
            Some(u) => live.push((u, change.seq)),
            None => gone.push(change),
        }
    }
    for part in live.chunks(PAGE / 2) {
        let body = part.iter().map(|(u, _)| owned(me, u)).collect::<AppResult<Vec<_>>>()?;
        upsert(me, "usage", "user_id,device_id,local_id", body).await?;
        local::done(db, &part.iter().map(|(_, seq)| *seq).collect::<Vec<_>>())?;
        out.sent += part.len();
    }
    for part in gone.chunks(IDS * 4) {
        let ids: Vec<&str> = part.iter().map(|c| c.id.as_str()).collect();
        let path = query("usage", &[("device_id", &format!("eq.{device}")), ("local_id", &list(&ids))]);
        write(me, Method::DELETE, &path, None, "return=minimal").await?;
        local::done(db, &part.iter().map(|c| c.seq).collect::<Vec<_>>())?;
        out.sent += part.len();
    }
    Ok(())
}

/// Sends what changed here. `statistics` is off while voice typing rewrites its rows.
pub async fn push(me: Me<'_>, db: &Db, statistics: bool) -> AppResult<Outcome> {
    let changes = local::pending(db)?;
    let mut out = Outcome::default();
    push_transcripts(me, db, &changes, &mut out).await?;
    push_recordings(me, db, &changes, &mut out).await?;
    if statistics {
        push_usage(me, db, &changes, &mut out).await?;
    }
    Ok(out)
}

pub async fn round(me: Me<'_>, db: &Db, statistics: bool) -> AppResult<Outcome> {
    let received = pull(me, db).await?;
    let mut out = push(me, db, statistics).await?;
    out.received = received;
    Ok(out)
}

// ---------- settings ----------

#[derive(Deserialize, Debug, Clone)]
pub struct CloudSettings {
    pub value: Value,
    pub updated_at: String,
}

pub async fn settings(me: Me<'_>) -> AppResult<Option<CloudSettings>> {
    let found = rows(me, "user_settings", &[("select", "value,updated_at")]).await?;
    Ok(typed::<CloudSettings>(found)?.into_iter().next())
}

pub async fn send_settings(me: Me<'_>, value: &Value) -> AppResult<String> {
    let at = now_iso();
    let row = json!({ "user_id": me.user, "value": value, "updated_at": at });
    upsert(me, "user_settings", "user_id", vec![row]).await?;
    Ok(at)
}

// ---------- learned words ----------

/// Keeps the corrections, names and languages the same on every device of the account. Only the version number is asked
/// for while nothing changed. Returns whether the words on this device are different now.
pub async fn learned_round(me: Me<'_>, db: &Db) -> AppResult<bool> {
    let seen = rows(me, "user_learned", &[("select", "version")]).await?;
    let version = seen.first().and_then(|r| r["version"].as_i64());
    let mut changed = false;
    let mut mine = learned::load(db)?;
    if let Some(v) = version.filter(|v| !matches!(learned::agreed(db), Ok(Some(a)) if a.version == *v)) {
        let found = rows(me, "user_learned", &[("select", "value,version")]).await?;
        let Some(row) = found.into_iter().next() else { return Ok(false) };
        let remote: Learned = serde_json::from_value(row["value"].clone())
            .map_err(|_| AppError::Cloud("The account holds learned words this version cannot read.".into()))?;
        (mine, changed) = learned::take_remote(db, row["version"].as_i64().unwrap_or(v), &remote)?;
    }
    let agreed = learned::agreed(db)?.filter(|_| version.is_some());
    if mine.same_as(&agreed.as_ref().map(|a| a.value.clone()).unwrap_or_default()) {
        return Ok(changed);
    }
    let (next, request) = match agreed {
        // Only over the version that was read: when another device was faster, the next round joins both.
        Some(a) => {
            let (user, at) = (format!("eq.{}", me.user), format!("eq.{}", a.version));
            let path = query("user_learned", &[("user_id", &user), ("version", &at), ("select", "version")]);
            let request =
                me.api.request(Method::PATCH, &path, Some(me.token)).header("Prefer", "return=representation");
            (a.version + 1, request.json(&json!({ "value": mine, "version": a.version + 1 })))
        }
        // The first device of the account. If another one is first after all, the next round joins both.
        None => {
            let path = query("user_learned", &[("on_conflict", "user_id"), ("select", "version")]);
            let prefer = "resolution=ignore-duplicates,return=representation";
            let request = me.api.request(Method::POST, &path, Some(me.token)).header("Prefer", prefer);
            (1, request.json(&json!([{ "user_id": me.user, "value": mine, "version": 1 }])))
        }
    };
    if me.api.send(request).await?.as_array().is_some_and(|rows| !rows.is_empty()) {
        learned::set_agreed(db, next, &mine)?;
    }
    Ok(changed)
}

// ---------- the account as a whole ----------

pub async fn summary(me: Me<'_>) -> AppResult<Summary> {
    let req = me.api.request(Method::POST, "/rest/v1/rpc/account_summary", Some(me.token)).json(&json!({}));
    serde_json::from_value(me.api.send(req).await?)
        .map_err(|_| AppError::Cloud("The account service sent an unexpected answer.".into()))
}

/// Everything the account holds, for a safety copy or a download. Never tokens or keys.
pub async fn export(me: Me<'_>) -> AppResult<Value> {
    let q = [("select", "*"), ("deleted_at", "is.null"), ("order", "created_at.asc,id.asc")];
    let transcripts = typed(all_rows(me, "transcripts", &q, TRANSCRIPT_PAGE).await?)?;
    let transcripts = bundles(me, transcripts).await?;
    let q = [("select", "*"), ("deleted_at", "is.null"), ("order", "created_at.asc,id.asc")];
    let recordings = typed::<Recording>(all_rows(me, "recordings", &q, PAGE).await?)?;
    let q = [("select", "*"), ("order", "at.asc,device_id.asc,local_id.asc")];
    let usage = typed::<Usage>(all_rows(me, "usage", &q, PAGE).await?)?;
    let settings = settings(me).await?.map(|s| s.value);
    let learned = rows(me, "user_learned", &[("select", "value")]).await?.into_iter().next();
    Ok(json!({
        "exported_at": now_iso(),
        "transcripts": transcripts,
        "recordings": recordings,
        "statistics": usage,
        "settings": settings,
        "learned": learned.map(|r| r["value"].clone()),
    }))
}

async fn call(me: Me<'_>, function: &str, body: Value) -> AppResult<()> {
    let path = format!("/rest/v1/rpc/{function}");
    me.api.send(me.api.request(Method::POST, &path, Some(me.token)).json(&body)).await.map(|_| ())
}

/// The account that is given up agrees to be taken over by `target`.
pub async fn offer(me: Me<'_>, target: &str) -> AppResult<()> {
    call(me, "offer_account", json!({ "target": target })).await
}

/// `me` stays. With `take_other`, the other account's data replaces its own.
pub async fn merge(me: Me<'_>, other: &str, take_other: bool) -> AppResult<()> {
    call(me, "merge_account", json!({ "other": other, "take_other": take_other })).await
}

pub async fn remove_sign_in(me: Me<'_>, identity: &str) -> AppResult<()> {
    call(me, "remove_sign_in", json!({ "identity": identity })).await
}

pub async fn delete_account(me: Me<'_>) -> AppResult<()> {
    call(me, "delete_my_account", json!({})).await
}

/// Removes everything stored for the account; the account itself stays.
pub async fn delete_data(me: Me<'_>) -> AppResult<()> {
    let user = format!("eq.{}", me.user);
    for table in ["transcripts", "recordings", "usage", "user_settings", "user_learned"] {
        let path = query(table, &[("user_id", &user)]);
        write(me, Method::DELETE, &path, None, "return=minimal").await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::fake;
    use super::super::local::tests::sample;
    use super::*;
    use crate::storage::transcripts;

    fn me(api: &Api) -> Me<'_> {
        Me { api, token: "tok", user: "u1" }
    }

    fn row(id: &str, title: &str, deleted: bool) -> Value {
        json!({
            "user_id": "u1", "id": id, "title": title, "source_type": "file", "source_id": null,
            "original_text": "text", "enhanced_text": null, "selected_text_version": "original",
            "detected_language": "en", "provider": "openai", "model": "m", "duration_ms": 5, "status": "completed",
            "created_at": "2026-01-01T10:00:00+00:00", "updated_at": "2026-01-01T10:00:00+00:00",
            "is_favorite": false, "folder": null, "synced_at": "2026-01-01T10:00:01+00:00",
            "deleted_at": if deleted { json!("2026-01-01T10:00:00+00:00") } else { Value::Null },
        })
    }

    #[tokio::test]
    async fn a_round_takes_first_then_sends_what_changed_here() {
        let db = Db::open_in_memory().unwrap();
        let mine = sample(&db, "Mine");
        let remote = row("r1", "Theirs", false);
        let (api, log) = fake::serve(move |a| {
            let table = a.path.split(['?', '/']).nth(3).unwrap_or("");
            let body = match (a.method.as_str(), table) {
                ("GET", "transcripts") => Value::Array(vec![remote.clone()]).to_string(),
                ("GET", _) => "[]".into(),
                _ => String::new(),
            };
            (200, body)
        });
        let out = round(me(&api), &db, true).await.unwrap();
        assert_eq!((out.received, out.sent), (1, 1));
        assert_eq!(transcripts::get(&db, "r1").unwrap().title, "Theirs");
        assert!(!local::has_pending(&db).unwrap());
        let asked = log.lock().unwrap().clone();
        let first_write = asked.iter().position(|a| a.method != "GET").unwrap();
        assert!(asked[..first_write].iter().all(|a| a.method == "GET"));
        let sent = asked.iter().find(|a| a.method == "POST" && a.path.starts_with("/rest/v1/transcripts?")).unwrap();
        assert!(sent.body.contains(&mine) && sent.body.contains("\"user_id\":\"u1\""));
        assert!(sent.head.contains("resolution=merge-duplicates"));
        assert!(!asked.iter().any(|a| a.body.contains("private.mp3")), "paths never leave the PC");
        // The next round reads from where the last one ended.
        log.lock().unwrap().clear();
        round(me(&api), &db, true).await.unwrap();
        assert!(log.lock().unwrap()[0].path.contains("synced_at=gte.2026-01-01T09%3A58%3A01"));
    }

    #[tokio::test]
    async fn a_deletion_travels_as_a_mark_without_the_text() {
        let db = Db::open_in_memory().unwrap();
        let id = sample(&db, "Gone");
        transcripts::delete(&db, &id).unwrap();
        let (api, log) = fake::serve(|_| (200, String::new()));
        assert_eq!(push(me(&api), &db, true).await.unwrap().sent, 1);
        let asked = log.lock().unwrap().clone();
        assert_eq!(asked[0].method, "PATCH");
        assert!(asked[0].body.contains("deleted_at") && asked[0].body.contains("\"original_text\":\"\""));
        assert!(asked[0].path.contains(&id));
        assert_eq!(asked.iter().filter(|a| a.method == "DELETE").count(), 2);
    }

    #[tokio::test]
    async fn a_failed_send_stays_in_the_queue() {
        let db = Db::open_in_memory().unwrap();
        sample(&db, "Mine");
        let (api, _) = fake::serve(|_| (500, r#"{"message":"down"}"#.into()));
        assert!(push(me(&api), &db, true).await.is_err());
        assert!(local::has_pending(&db).unwrap());
    }

    #[tokio::test]
    async fn a_deletion_elsewhere_removes_it_here() {
        let db = Db::open_in_memory().unwrap();
        let id = sample(&db, "Old");
        local::done(&db, &[local::pending(&db).unwrap()[0].seq]).unwrap();
        local::set_value(&db, CURSOR_KEY, &Cursor { transcripts: Some("2026-01-01T00:00:00Z".into()), usage: None })
            .unwrap();
        let mut gone = row(&id, "", true);
        gone["updated_at"] = json!("2999-01-01T00:00:00+00:00");
        let (api, _) = fake::serve(move |a| {
            (
                200,
                if a.path.starts_with("/rest/v1/transcripts?") {
                    Value::Array(vec![gone.clone()]).to_string()
                } else {
                    "[]".into()
                },
            )
        });
        assert_eq!(pull(me(&api), &db).await.unwrap(), 1);
        assert!(local::bundle(&db, &id).unwrap().is_none());
    }

    #[tokio::test]
    async fn learned_words_travel_both_ways_and_rest_when_nothing_changed() {
        let db = Db::open_in_memory().unwrap();
        learned::change(&db, |l| l.add_correction("claud", "Claude", 1, false)).unwrap();
        let (api, log) = fake::serve(|a| {
            let body = match a.method.as_str() {
                "GET" if a.path.contains("value") => {
                    r#"[{"version":3,"value":{"corrections":[{"heard":"vois","meant":"Voiscription","count":2}]}}]"#
                }
                "GET" => r#"[{"version":3}]"#,
                _ => r#"[{"version":4}]"#,
            };
            (200, body.into())
        });
        assert!(learned_round(me(&api), &db).await.unwrap());
        assert_eq!(learned::load(&db).unwrap().corrections.len(), 2);
        assert_eq!(learned::agreed(&db).unwrap().unwrap().version, 4);
        let asked = log.lock().unwrap().clone();
        let sent = asked.iter().find(|a| a.method == "PATCH").unwrap();
        assert!(sent.path.contains("version=eq.3"));
        assert!(sent.body.contains("Claude") && sent.body.contains("Voiscription"));

        // The account is at version 4 now: only the number is asked for, and nothing is sent.
        let (api, log) = fake::serve(|_| (200, r#"[{"version":4}]"#.into()));
        assert!(!learned_round(me(&api), &db).await.unwrap());
        assert_eq!(log.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn another_device_was_faster() {
        let db = Db::open_in_memory().unwrap();
        learned::set_agreed(&db, 1, &Learned::default()).unwrap();
        learned::change(&db, |l| l.add_correction("claud", "Claude", 1, false)).unwrap();
        // The write finds no row with that version: what was agreed stays, so the next round joins both.
        let (api, _) = fake::serve(|a| (200, if a.method == "GET" { r#"[{"version":1}]"# } else { "[]" }.into()));
        assert!(!learned_round(me(&api), &db).await.unwrap());
        assert_eq!(learned::agreed(&db).unwrap().unwrap().version, 1);
        assert_eq!(learned::load(&db).unwrap().corrections.len(), 1);
    }

    #[test]
    fn only_ids_go_into_addresses() {
        assert_eq!(list(&["a-1", "b,c", "x\")", "d_2"]), "in.(\"a-1\",\"d_2\")");
    }
}
