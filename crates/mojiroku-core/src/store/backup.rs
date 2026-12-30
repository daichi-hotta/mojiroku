//! A copy of the history in a file, and recordings brought back from one (ADR-0094).
//!
//! Bringing back only adds: a recording that is here stays as it is, whatever the copy says.
use std::path::Path;

use super::*;
use crate::backup::{cannot_read, cannot_write, copy_file};

/// Tables with a `recording_id` that a recording does not take along: work that was waiting on the other
/// computer, and files in a folder of it. A backup does not hold them either: a job has a copy of the terms.
const LEFT_OUT: [&str; 3] = ["jobs", "minutes_files", "minutes_files_owed"];

/// A copy that [`SqliteStore::open_backup`] made ready.
pub struct Backup {
    store: SqliteStore,
    /// Goes away with the value.
    _dir: tempfile::TempDir,
    path: String,
}

impl Backup {
    /// The recordings in it that `store` does not have.
    pub fn missing_from(&self, store: &SqliteStore) -> Result<Vec<String>> {
        let here = ids(&store.conn())?;
        let mut missing = ids(&self.store.conn()).map_err(unreadable)?;
        missing.retain(|id| !here.contains(id));
        Ok(missing)
    }
}

/// Only ids that the app can have made: they become names of files.
fn ids(conn: &Connection) -> Result<Vec<String>> {
    let mut stmt = conn.prepare("SELECT id FROM recordings ORDER BY created_at")?;
    let ids = stmt
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(ids
        .into_iter()
        .filter(|id| uuid::Uuid::parse_str(id).is_ok_and(|u| u.hyphenated().to_string() == *id))
        .collect())
}

impl SqliteStore {
    /// Writes everything into a new file. What the user deleted is not in it, also not in unused pages. Returns
    /// the ids of the recordings in it.
    pub fn back_up(&self, to: &Path) -> Result<Vec<String>> {
        let to_text = to
            .to_str()
            .ok_or_else(|| CoreError::Db("error.backup.write".into()))?;
        self.conn().execute("VACUUM INTO ?1", params![to_text])?;
        let copy = Connection::open(to)?;
        for table in LEFT_OUT {
            copy.execute(&format!("DELETE FROM {table}"), [])?;
        }
        // The search index drops the words of deleted recordings only when it is put in order.
        copy.execute_batch("INSERT INTO rec_fts(rec_fts) VALUES('optimize'); VACUUM;")?;
        let ids = ids(&copy)?;
        copy.close().map_err(|(_, e)| e)?;
        Ok(ids)
    }

    /// Makes a file from [`SqliteStore::back_up`] ready to be read. Works on a copy in `scratch`, because an
    /// older one has to be brought to the tables of today, and the disk may be read-only.
    pub fn open_backup(file: &Path, scratch: &Path) -> Result<Backup> {
        let from = std::fs::File::open(file).map_err(cannot_read)?;
        let dir = tempfile::tempdir_in(scratch).map_err(cannot_write)?;
        let path = dir.path().join("backup.db");
        copy_file(from, &path, |_| Ok(()))?;
        let conn = Connection::open(&path)?;
        let is_ours = |conn: &Connection| -> rusqlite::Result<(i64, bool)> {
            let version = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
            let has = conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'recordings')",
                [],
                |r| r.get(0),
            )?;
            Ok((version, has))
        };
        match is_ours(&conn) {
            Ok((version, _)) if version > SCHEMA_VERSION => {
                return Err(CoreError::Db("error.backup.newer".into()))
            }
            Ok((1.., true)) => {}
            _ => return Err(CoreError::Db("error.backup.unreadable".into())),
        }
        Ok(Backup {
            store: Self::init(conn).map_err(|e| match no_room(&e) {
                true => CoreError::Db(format!("error.backup.write: {e}")),
                false => unreadable(e),
            })?,
            path: path.to_string_lossy().into_owned(),
            _dir: dir,
        })
    }

    /// Adds these recordings of a backup with all that belongs to them, or nothing. One that came here
    /// meanwhile stays as it is.
    pub fn restore(&self, backup: &Backup, recordings: &[String]) -> Result<()> {
        let mut conn = self.conn();
        conn.execute("ATTACH ?1 AS backup", params![backup.path])
            .map_err(|e| unreadable(e.into()))?;
        let done = restore_attached(&mut conn, recordings);
        let detached = conn.execute_batch("DETACH backup");
        // SQLite's own words for a damaged file. The backup is the one that nobody has read to its end.
        done.map_err(|e| match e {
            CoreError::Db(e) if e.contains("malformed") || e.contains("not a database") => {
                unreadable(CoreError::Db(e))
            }
            e => CoreError::Db(format!("error.backup.write: {e}")),
        })?;
        Ok(detached?)
    }
}

/// SQLite's words when this computer is the reason, and not the backup.
fn no_room(e: &CoreError) -> bool {
    let e = e.to_string();
    ["disk is full", "disk I/O error", "unable to open"]
        .iter()
        .any(|words| e.contains(words))
}

fn unreadable(e: CoreError) -> CoreError {
    CoreError::Db(format!("error.backup.unreadable: {e}"))
}

/// The columns of a table, without a number that SQLite gives a row.
fn columns(conn: &Connection, table: &str) -> Result<String> {
    let mut stmt = conn.prepare("SELECT name FROM pragma_table_info(?1) WHERE pk = 0 OR type <> 'INTEGER' OR (SELECT COUNT(*) FROM pragma_table_info(?1) WHERE pk > 0) > 1")?;
    let names = stmt
        .query_map(params![table], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(names
        .iter()
        .map(|name| format!("\"{name}\""))
        .collect::<Vec<_>>()
        .join(", "))
}

/// Every table with rows of a recording. Read from the database, so that a new one is not forgotten here.
fn tables_of_recordings(conn: &Connection) -> Result<Vec<String>> {
    let mut stmt = conn.prepare(
        "SELECT m.name FROM main.sqlite_master m JOIN pragma_table_info(m.name) c
         WHERE m.type = 'table' AND c.name = 'recording_id' ORDER BY m.name",
    )?;
    let names = stmt
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(names
        .into_iter()
        .filter(|name| !LEFT_OUT.contains(&name.as_str()))
        .collect())
}

fn restore_attached(conn: &mut Connection, recordings: &[String]) -> Result<()> {
    let tx = conn.transaction()?;
    tx.execute_batch(
        "CREATE TEMP TABLE IF NOT EXISTS restored (id TEXT PRIMARY KEY); DELETE FROM temp.restored;",
    )?;
    for id in recordings {
        tx.execute(
            "INSERT OR IGNORE INTO temp.restored
             SELECT id FROM backup.recordings WHERE id = ?1 AND id NOT IN (SELECT id FROM main.recordings)",
            params![id],
        )?;
    }
    let all = columns(&tx, "recordings")?;
    tx.execute_batch(&format!(
        "INSERT INTO main.recordings ({all})
         SELECT {all} FROM backup.recordings WHERE id IN (SELECT id FROM temp.restored)"
    ))?;
    // The people whom these recordings know. Somebody who is here keeps the name from here.
    let here = people(&tx)?;
    let all = columns(&tx, "speaker_library")?;
    tx.execute_batch(&format!(
        "INSERT OR IGNORE INTO main.speaker_library ({all})
         SELECT {all} FROM backup.speaker_library WHERE id IN (
           SELECT library_id FROM backup.speaker_matches WHERE recording_id IN (SELECT id FROM temp.restored)
           UNION
           SELECT library_id FROM backup.speaker_rejections WHERE recording_id IN (SELECT id FROM temp.restored))"
    ))?;
    for table in tables_of_recordings(&tx)? {
        if table == "summaries" {
            continue;
        }
        let all = columns(&tx, &table)?;
        tx.execute_batch(&format!(
            "INSERT INTO main.\"{table}\" ({all})
             SELECT {all} FROM backup.\"{table}\" WHERE recording_id IN (SELECT id FROM temp.restored)
             ORDER BY rowid"
        ))?;
    }
    restore_summaries(&tx)?;
    join_people(&tx, &here)?;
    // One spelling for a tag, as in `set_tag`.
    tx.execute_batch(
        "UPDATE main.recording_tags SET name = COALESCE(
           (SELECT t.name FROM main.recording_tags t
            WHERE t.key = recording_tags.key AND t.recording_id NOT IN (SELECT id FROM temp.restored) LIMIT 1),
           name)
         WHERE recording_id IN (SELECT id FROM temp.restored);
         DELETE FROM temp.restored;",
    )?;
    Ok(tx.commit()?)
}

/// The ids and names in the speaker library.
fn people(conn: &Connection) -> Result<Vec<(String, String)>> {
    let mut stmt = conn.prepare("SELECT id, name FROM main.speaker_library ORDER BY created_at")?;
    let people = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(people)
}

/// A person saved on two computers has two ids. With both in the library neither would be clearly the nearest
/// voice, and nobody would be named any more. So one who came with a backup and has the name and the voice of
/// somebody in `here` becomes that person.
fn join_people(tx: &Connection, here: &[(String, String)]) -> Result<()> {
    let voice = |id: &str| -> Result<Option<Vec<f32>>> {
        let mut stmt = tx.prepare(
            "SELECT e.vector FROM main.speaker_matches m JOIN main.speaker_embeddings e
               ON e.recording_id = m.recording_id AND e.speaker_id = m.speaker_id
             WHERE m.library_id = ?1 AND e.duration_ms >= ?2",
        )?;
        let voices = stmt
            .query_map(params![id, MIN_ENROLL_MS as i64], |r| {
                Ok(blob_to_f32(&r.get::<_, Vec<u8>>(0)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok((!voices.is_empty()).then(|| l2_mean(&voices)))
    };
    for (id, name) in people(tx)? {
        if here.iter().any(|(known, _)| *known == id) {
            continue;
        }
        let Some(own) = voice(&id)? else { continue };
        let mut alike: Vec<(f32, &str)> = Vec::new();
        for (known, _) in here
            .iter()
            .filter(|(_, n)| person_key(n) == person_key(&name))
        {
            let Some(theirs) = voice(known)?.filter(|v| v.len() == own.len()) else {
                continue;
            };
            alike.push((dot(&own, &theirs), known));
        }
        alike.sort_by(|a, b| b.0.total_cmp(&a.0));
        // As sure as for naming by voice: near enough, and nobody else of that name is nearly as near.
        let sure = |best: f32| {
            f64::from(best) >= AUTO_NAME_MIN_COSINE
                && alike
                    .get(1)
                    .is_none_or(|(next, _)| f64::from(best - next) >= AUTO_NAME_MIN_MARGIN)
        };
        if let Some((_, known)) = alike.first().filter(|(best, _)| sure(*best)) {
            for table in ["speaker_matches", "speaker_rejections"] {
                tx.execute(
                    &format!(
                        "UPDATE OR IGNORE main.{table} SET library_id = ?2 WHERE library_id = ?1"
                    ),
                    params![id, known],
                )?;
            }
            tx.execute(
                "DELETE FROM main.speaker_library WHERE id = ?1",
                params![id],
            )?;
        }
    }
    Ok(())
}

/// One by one, because the to-dos point to the number of their minutes, which is another one here.
fn restore_summaries(tx: &Connection) -> Result<()> {
    let old: Vec<i64> = tx
        .prepare(
            "SELECT id FROM backup.summaries
             WHERE recording_id IN (SELECT id FROM temp.restored) ORDER BY id",
        )?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let all = columns(tx, "summaries")?;
    let of_items = columns(tx, "action_items")?;
    let from_items = of_items.replace("\"summary_id\"", "?2");
    let summary = format!(
        "INSERT INTO main.summaries ({all}) SELECT {all} FROM backup.summaries WHERE id = ?1"
    );
    let items = format!(
        "INSERT INTO main.action_items ({of_items})
         SELECT {from_items} FROM backup.action_items WHERE summary_id = ?1 ORDER BY id"
    );
    for id in old {
        tx.execute(&summary, params![id])?;
        tx.execute(&items, params![id, tx.last_insert_rowid()])?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "11111111-1111-4111-8111-111111111111";
    const B: &str = "22222222-2222-4222-8222-222222222222";

    fn save(store: &SqliteStore, id: &str, title: &str, text: &str) {
        let rec = Recording {
            id: id.into(),
            source_type: SourceType::Mic,
            title: Some(title.into()),
            duration_ms: 9_000,
            sample_rate: 16_000,
            created_at: "2026-12-29T00:00:00Z".into(),
        };
        let transcript = Transcript {
            language: Some("ja".into()),
            segments: vec![Segment {
                idx: 0,
                start_ms: 0,
                end_ms: 9_000,
                text: text.into(),
                speaker_id: Some("S1".into()),
            }],
        };
        let speaker = Speaker {
            id: "S1".into(),
            label: "話者1".into(),
            display_name: Some("Kim".into()),
        };
        store.save_recording(&rec, &transcript, &[speaker]).unwrap();
        let item = |text: &str| ActionItem {
            text: text.into(),
            assignee: None,
            due: None,
            done: false,
        };
        for n in 1..3 {
            let summary = Summary {
                template_id: "minutes".into(),
                content: format!("{title} {n}"),
                action_items: vec![item(&format!("{title} first {n}")), item("second")],
                stale: false,
            };
            store.save_summary(id, &summary).unwrap();
        }
        store
            .set_action_item_done(id, "minutes", 1, "second", true)
            .unwrap();
    }

    /// A row in every other table with something of a recording.
    fn fill(store: &SqliteStore, id: &str) {
        store.conn().execute_batch(&format!("
            INSERT INTO speaker_library (id, name) VALUES ('kim', 'Kim'), ('lee', 'Lee'), ('nobody', 'Park');
            INSERT INTO speaker_matches (recording_id, speaker_id, library_id, confidence) VALUES ('{id}', 'S1', 'kim', 0.9);
            INSERT INTO speaker_rejections (recording_id, library_id) VALUES ('{id}', 'lee');
            INSERT INTO speaker_embeddings VALUES ('{id}', 'S1', x'0000803f', 'm', 9000);
            INSERT INTO speaker_corrections (recording_id, idx, corrected) VALUES ('{id}', 0, 'S1');
            INSERT INTO live_captions (recording_id, caption_id, text, committed) VALUES ('{id}', 0, 'live', 1);
            INSERT INTO live_translations VALUES ('{id}', 0, 0, 'live', 'en', 'live');
            INSERT INTO segment_translations VALUES ('{id}', 'en', 'text', 'text');
            INSERT INTO minutes_files_owed (recording_id, folder) VALUES ('{id}', '');
            INSERT INTO jobs (id, recording_id, kind, status, params) VALUES ('j', '{id}', 'transcribe', 'pending', '{{}}');
        ")).unwrap();
        store.set_participants(id, &["Kim".into()]).unwrap();
        store.set_note(id, "a note").unwrap();
        store.set_tag(id, "Sales", true).unwrap();
    }

    /// All that the tables hold of a recording, without the numbers of rows.
    fn rows(store: &SqliteStore, id: &str) -> Vec<(String, Vec<String>)> {
        let conn = store.conn();
        let mut all = Vec::new();
        let mut read = |table: &str, from: &str| {
            let columns = columns(&conn, table)
                .unwrap()
                .replace("\"summary_id\", ", "");
            let count = columns.split(", ").count();
            let mut stmt = conn
                .prepare(&format!(
                    "SELECT {columns} FROM {table} WHERE {from} ORDER BY rowid"
                ))
                .unwrap();
            let rows = stmt
                .query_map(params![id], |r| {
                    let values = (0..count).map(|i| r.get::<_, rusqlite::types::Value>(i));
                    Ok(format!(
                        "{:?}",
                        values.collect::<rusqlite::Result<Vec<_>>>()?
                    ))
                })
                .unwrap();
            all.push((
                table.to_string(),
                rows.collect::<rusqlite::Result<_>>().unwrap(),
            ));
        };
        read("recordings", "id = ?1");
        for table in tables_of_recordings(&conn).unwrap() {
            read(&table, "recording_id = ?1");
        }
        read(
            "action_items",
            "summary_id IN (SELECT id FROM summaries WHERE recording_id = ?1)",
        );
        all
    }

    fn backed_up(store: &SqliteStore, dir: &Path) -> Backup {
        let file = dir.join("history.db");
        store.back_up(&file).unwrap();
        SqliteStore::open_backup(&file, dir).unwrap()
    }

    #[test]
    fn a_deleted_recording_comes_back_with_all_that_belongs_to_it() {
        let dir = tempfile::tempdir().unwrap();
        let s = SqliteStore::open(&dir.path().join("a.db")).unwrap();
        save(&s, A, "Budget", "予算の話をしました");
        fill(&s, A);
        save(&s, B, "Hiring", "採用の話をしました");
        let before = (rows(&s, A), rows(&s, B));
        for (table, rows) in &before.0 {
            assert!(!rows.is_empty(), "the test needs a row in {table}");
        }
        let backup = backed_up(&s, dir.path());
        for table in LEFT_OUT {
            let count = format!("SELECT COUNT(*) FROM {table}");
            let count = |s: &SqliteStore| s.conn().query_row(&count, [], |r| r.get::<_, i64>(0));
            assert_eq!(count(&backup.store).unwrap(), 0, "{table}");
        }
        assert!(backup.missing_from(&s).unwrap().is_empty());

        s.delete_recording(A).unwrap();
        s.rename_recording(B, Some("Hiring plan")).unwrap();
        s.rename_library_speaker("kim", "Kim H.").unwrap();
        s.delete_library_speaker("lee").unwrap();
        s.delete_library_speaker("nobody").unwrap();
        let missing = backup.missing_from(&s).unwrap();
        assert_eq!(missing, [A]);
        // Also one that is here is asked for. It stays as it is.
        s.restore(&backup, &[A.into(), B.into()]).unwrap();

        assert_eq!(rows(&s, A), before.0);
        assert_eq!(
            s.get_recording_detail(B)
                .unwrap()
                .unwrap()
                .recording
                .title
                .unwrap(),
            "Hiring plan"
        );
        assert_eq!(s.list_recordings().unwrap().len(), 2);
        // The to-dos are at their own minutes, and the search finds the words.
        let open = s.list_open_action_items().unwrap();
        assert!(open
            .iter()
            .any(|i| i.recording_id == A && i.text == "Budget first 2"));
        assert_eq!(open.len(), 2);
        assert_eq!(s.search_recordings("予算の話").unwrap().len(), 1);
        // People who are here keep their name. Only people whom the recording knows come back.
        let mut people: Vec<_> = s
            .list_library_speakers()
            .unwrap()
            .into_iter()
            .map(|p| p.name)
            .collect();
        people.sort();
        assert_eq!(people, ["Kim H.", "Lee"]);
        // Work that was waiting does not begin by itself.
        let left: i64 = s
            .conn()
            .query_row(
                "SELECT (SELECT COUNT(*) FROM jobs) + (SELECT COUNT(*) FROM minutes_files_owed)",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(left, 0);
        // A second time there is nothing to do, and it does not fail.
        s.restore(&backup, &missing).unwrap();
        assert_eq!(rows(&s, A), before.0);
    }

    #[test]
    fn a_person_of_both_computers_is_one_afterwards() {
        let dir = tempfile::tempdir().unwrap();
        // The voice of S1 in the recording is linked to this person.
        let link = |s: &SqliteStore,
                    recording: &str,
                    person: &str,
                    name: &str,
                    voice: [f32; 2],
                    long: i64| {
            s.add_library_speaker(person, name).unwrap();
            s.conn()
                .execute(
                    "INSERT INTO speaker_embeddings VALUES (?1, 'S1', ?2, 'm', ?3)",
                    params![recording, voice.map(f32::to_le_bytes).concat(), long],
                )
                .unwrap();
            s.conn()
                .execute(
                    "INSERT INTO speaker_matches (recording_id, speaker_id, library_id, confidence) VALUES (?1, 'S1', ?2, 1.0)",
                    params![recording, person],
                )
                .unwrap();
        };
        let old = SqliteStore::open(&dir.path().join("old.db")).unwrap();
        save(&old, A, "Budget", "text");
        link(&old, A, "kim-old", "Kim", [1.0, 0.0], 20_000);
        let backup = backed_up(&old, dir.path());
        for (voice, long, name, people, linked) in [
            ([0.8, 0.6], 20_000, "Kim", 1, "kim-new"),
            // Another voice or another name is another person, and a short voice tells nothing.
            ([0.6, 0.8], 20_000, "Kim", 2, "kim-old"),
            ([1.0, 0.0], 20_000, "Lee", 2, "kim-old"),
            ([1.0, 0.0], 19_999, "Kim", 2, "kim-old"),
        ] {
            let new = SqliteStore::open_in_memory().unwrap();
            save(&new, B, "Hiring", "text");
            link(&new, B, "kim-new", name, voice, long);
            new.restore(&backup, &[A.into()]).unwrap();
            assert_eq!(new.list_library_speakers().unwrap().len(), people);
            let to: String = new
                .conn()
                .query_row(
                    "SELECT library_id FROM speaker_matches WHERE recording_id = ?1",
                    params![A],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(to, linked, "{voice:?} {name}");
        }
        // Two people of that name whose voices are about as near: nobody can tell which one it is.
        let new = SqliteStore::open_in_memory().unwrap();
        const C: &str = "33333333-3333-4333-8333-333333333333";
        for (recording, person, voice) in [(B, "kim-1", [0.8, 0.6]), (C, "kim-2", [0.79, 0.613])] {
            save(&new, recording, "Hiring", "text");
            link(&new, recording, person, "Kim", voice, 20_000);
        }
        new.restore(&backup, &[A.into()]).unwrap();
        assert_eq!(new.list_library_speakers().unwrap().len(), 3);
    }

    #[test]
    fn a_backup_from_an_older_version_can_be_read() {
        let dir = tempfile::tempdir().unwrap();
        let s = SqliteStore::open(&dir.path().join("a.db")).unwrap();
        save(&s, A, "Budget", "text");
        let file = dir.path().join("history.db");
        s.back_up(&file).unwrap();
        Connection::open(&file)
            .unwrap()
            .execute_batch(
                "DROP TABLE recording_tags; DROP TABLE recording_notes; PRAGMA user_version=17;",
            )
            .unwrap();
        let before = std::fs::read(&file).unwrap();
        let backup = SqliteStore::open_backup(&file, dir.path()).unwrap();
        let other = SqliteStore::open_in_memory().unwrap();
        other
            .restore(&backup, &backup.missing_from(&other).unwrap())
            .unwrap();
        assert_eq!(other.list_recordings().unwrap().len(), 1);
        assert_eq!(
            std::fs::read(&file).unwrap(),
            before,
            "the file of the user stays as it was"
        );
        // The place where it was read is empty again.
        drop(backup);
        let left = std::fs::read_dir(dir.path())
            .unwrap()
            .filter(|e| e.as_ref().unwrap().path().is_dir())
            .count();
        assert_eq!(left, 0);
    }

    #[test]
    fn other_files_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("x.db");
        let refused = || match SqliteStore::open_backup(&file, dir.path()) {
            Ok(_) => panic!("read"),
            Err(e) => e.to_string(),
        };
        std::fs::write(&file, "no database, but a long enough text ".repeat(40)).unwrap();
        assert!(refused().ends_with("error.backup.unreadable"));
        std::fs::write(&file, "").unwrap();
        assert!(refused().ends_with("error.backup.unreadable"));
        let newer = format!(
            "CREATE TABLE recordings (id); PRAGMA user_version={};",
            SCHEMA_VERSION + 1
        );
        Connection::open(&file)
            .unwrap()
            .execute_batch(&newer)
            .unwrap();
        assert!(refused().ends_with("error.backup.newer"));
    }

    #[test]
    fn a_failure_brings_nothing_back() {
        let dir = tempfile::tempdir().unwrap();
        let s = SqliteStore::open(&dir.path().join("a.db")).unwrap();
        save(&s, A, "Budget", "text");
        let backup = backed_up(&s, dir.path());
        s.delete_recording(A).unwrap();
        s.conn().execute_batch("CREATE TRIGGER t BEFORE INSERT ON action_items BEGIN SELECT RAISE(FAIL, 'full'); END;").unwrap();
        assert!(s.restore(&backup, &[A.into()]).is_err());
        assert!(s.list_recordings().unwrap().is_empty());
        s.conn().execute_batch("DROP TRIGGER t;").unwrap();
        s.restore(&backup, &[A.into()]).unwrap();
        assert_eq!(s.list_recordings().unwrap().len(), 1);
    }

    #[test]
    fn deleted_words_are_not_in_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let s = SqliteStore::open(&dir.path().join("a.db")).unwrap();
        save(&s, A, "Budget", "kept words");
        save(&s, B, "Secret", "zanzibar");
        s.delete_recording(B).unwrap();
        let file = dir.path().join("history.db");
        s.back_up(&file).unwrap();
        let bytes = std::fs::read(&file).unwrap();
        let has = |text: &[u8]| bytes.windows(text.len()).any(|w| w == text);
        assert!(has(b"kept words"));
        assert!(!has(b"zanzibar") && !has(b"zan") && !has(b"ibar"));
        // Nothing beside it, and a second one does not write over it.
        assert!(!dir.path().join("history.db-wal").exists());
        assert!(s.back_up(&file).is_err());
    }

    #[test]
    fn a_tag_takes_the_spelling_that_is_here() {
        let dir = tempfile::tempdir().unwrap();
        let s = SqliteStore::open(&dir.path().join("a.db")).unwrap();
        save(&s, A, "Budget", "text");
        s.set_tag(A, "SALES", true).unwrap();
        let backup = backed_up(&s, dir.path());
        s.delete_recording(A).unwrap();
        save(&s, B, "Hiring", "text");
        s.set_tag(B, "Sales", true).unwrap();
        s.restore(&backup, &[A.into()]).unwrap();
        assert_eq!(s.tags(A).unwrap(), ["Sales"]);
    }
}
