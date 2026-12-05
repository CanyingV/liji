use std::fs;
use std::path::{Path, PathBuf};

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use rusqlite::Connection;
use serde::Serialize;
use serde_json::{json, Value};
use tauri::{AppHandle, Manager, State};

use crate::db::{self, AppState};
use crate::xlsx::{self, Cell, Sheets};

#[derive(Debug, Serialize)]
pub enum ApiError {
    Db(String),
    Msg(String),
}

impl From<rusqlite::Error> for ApiError {
    fn from(value: rusqlite::Error) -> Self {
        ApiError::Db(value.to_string())
    }
}

impl From<String> for ApiError {
    fn from(value: String) -> Self {
        ApiError::Msg(value)
    }
}

fn ok(body: Value) -> Value {
    json!({"ok": true, "status": 200, "body": body})
}

fn created(body: Value) -> Value {
    json!({"ok": true, "status": 201, "body": body})
}

fn fail(message: impl AsRef<str>, status: u16) -> Value {
    json!({"ok": false, "status": status, "body": {"ok": false, "error": message.as_ref()}})
}

fn str_field(body: Option<&Value>, key: &str) -> String {
    body.and_then(|b| b.get(key))
        .map(|v| match v {
            Value::String(s) => s.clone(),
            Value::Number(n) => n.to_string(),
            _ => String::new(),
        })
        .unwrap_or_default()
        .trim()
        .to_string()
}

fn raw_field(body: Option<&Value>, key: &str) -> String {
    body.and_then(|b| b.get(key))
        .map(|v| match v {
            Value::String(s) => s.clone(),
            Value::Number(n) => n.to_string(),
            _ => String::new(),
        })
        .unwrap_or_default()
}

fn int_field(body: Option<&Value>, key: &str) -> i64 {
    raw_field(body, key).trim().parse::<i64>().unwrap_or(0)
}

fn float_field(body: Option<&Value>, key: &str) -> f64 {
    raw_field(body, key).trim().parse::<f64>().unwrap_or(0.0)
}

pub(crate) fn id_of(path: &str, prefix: &str) -> Option<i64> {
    path.strip_prefix(prefix)
        .and_then(|s| s.split('/').next())
        .and_then(|s| s.parse::<i64>().ok())
}

#[tauri::command]
pub fn api(
    method: String,
    path: String,
    body: Option<Value>,
    state: State<'_, AppState>,
) -> Result<Value, ApiError> {
    let mut conn = state.conn.lock().map_err(|_| "数据库锁失败".to_string())?;
    let b = body.as_ref();
    let m = method.as_str();
    let p = path.as_str();

    let resp = if p == "/api/dashboard" && m == "GET" {
        ok(db::get_dashboard_page(&conn)?)
    } else if p == "/api/stats" && m == "GET" {
        ok(db::get_stats_page(&conn)?)
    } else if p == "/api/bills" && m == "GET" {
        ok(db::get_bills_page(&conn)?)
    } else if p == "/api/bills" && m == "POST" {
        let name = str_field(b, "name");
        if name.is_empty() {
            fail("礼单名称不能为空", 400)
        } else {
            let id = db::create_bill(&conn, &name, &raw_field(b, "date"))?;
            created(json!({"ok": true, "id": id}))
        }
    } else if let Some(id) = id_of(p, "/api/bills/") {
        if p.ends_with("/people") && m == "GET" {
            match db::get_people_by_bill(&conn, id)? {
                Some(people) => ok(json!({"people": people})),
                None => fail("礼单不存在", 404),
            }
        } else if p.ends_with("/people") && m == "POST" {
            if !db::bill_exists(&conn, id) {
                fail("礼单不存在", 404)
            } else {
                let name = str_field(b, "name");
                if name.is_empty() {
                    fail("姓名不能为空", 400)
                } else {
                    let row_id = db::create_person(
                        &conn,
                        id,
                        &name,
                        int_field(b, "relation_id"),
                        float_field(b, "amount"),
                        &raw_field(b, "note"),
                    )?;
                    created(json!({"ok": true, "id": row_id}))
                }
            }
        } else if m == "GET" {
            match db::get_bill_page(&conn, id)? {
                Some(page) => ok(page),
                None => fail("礼单不存在", 404),
            }
        } else if m == "PUT" {
            let name = str_field(b, "name");
            if name.is_empty() {
                fail("礼单名称不能为空", 400)
            } else if !db::bill_exists(&conn, id) {
                fail("礼单不存在", 404)
            } else {
                db::update_bill(&conn, id, &name, &raw_field(b, "date"))?;
                ok(json!({"ok": true}))
            }
        } else if m == "DELETE" {
            if !db::bill_exists(&conn, id) {
                fail("礼单不存在", 404)
            } else {
                db::delete_bill(&conn, id)?;
                ok(json!({"ok": true}))
            }
        } else {
            fail("接口不存在", 404)
        }
    } else if let Some(id) = id_of(p, "/api/people/") {
        match m {
            "GET" => match db::get_person(&conn, id)? {
                Some(row) => ok(row),
                None => fail("记录不存在", 404),
            },
            "PUT" => {
                if db::get_person(&conn, id)?.is_none() {
                    fail("记录不存在", 404)
                } else {
                    db::update_person(
                        &conn,
                        id,
                        int_field(b, "bill_id"),
                        &str_field(b, "name"),
                        int_field(b, "relation_id"),
                        float_field(b, "amount"),
                        &raw_field(b, "note"),
                    )?;
                    ok(json!({"ok": true}))
                }
            }
            "DELETE" => {
                db::delete_person(&conn, id)?;
                ok(json!({"ok": true}))
            }
            _ => fail("接口不存在", 404),
        }
    } else if p == "/api/expenses" && m == "GET" {
        ok(db::get_expenses_page(&conn)?)
    } else if p == "/api/expenses" && m == "POST" {
        let name = str_field(b, "name");
        if name.is_empty() {
            fail("姓名不能为空", 400)
        } else {
            let id = db::create_expense(
                &conn,
                &name,
                float_field(b, "amount"),
                &raw_field(b, "date"),
                int_field(b, "relation_id"),
                int_field(b, "cate_id"),
            )?;
            created(json!({"ok": true, "id": id}))
        }
    } else if let Some(id) = id_of(p, "/api/expenses/") {
        match m {
            "GET" => match db::get_expense(&conn, id)? {
                Some(row) => ok(row),
                None => fail("记录不存在", 404),
            },
            "PUT" => {
                if db::get_expense(&conn, id)?.is_none() {
                    fail("记录不存在", 404)
                } else {
                    db::update_expense(
                        &conn,
                        id,
                        &str_field(b, "name"),
                        float_field(b, "amount"),
                        &raw_field(b, "date"),
                        int_field(b, "relation_id"),
                        int_field(b, "cate_id"),
                    )?;
                    ok(json!({"ok": true}))
                }
            }
            "DELETE" => {
                db::delete_expense(&conn, id)?;
                ok(json!({"ok": true}))
            }
            _ => fail("接口不存在", 404),
        }
    } else if p == "/api/relations" || p == "/api/categories" {
        let kind = if p == "/api/relations" { "relation" } else { "category" };
        match m {
            "GET" => {
                let rows = db::get_manage(&conn, kind)?;
                if kind == "relation" {
                    ok(json!({"relations": rows}))
                } else {
                    ok(json!({"categories": rows}))
                }
            }
            "POST" => {
                let name = str_field(b, "name");
                if name.is_empty() {
                    fail("名称不能为空", 400)
                } else {
                    let id = db::add_manage(&conn, kind, &name)?;
                    created(json!({"ok": true, "id": id}))
                }
            }
            _ => fail("接口不存在", 404),
        }
    } else if let Some(id) = id_of(p, "/api/relations/").or_else(|| id_of(p, "/api/categories/")) {
        let kind = if p.starts_with("/api/relations/") { "relation" } else { "category" };
        match m {
            "PUT" => {
                let name = str_field(b, "name");
                if name.is_empty() {
                    fail("名称不能为空", 400)
                } else {
                    db::update_manage(&conn, kind, id, &name)?;
                    ok(json!({"ok": true}))
                }
            }
            "DELETE" => {
                if db::manage_in_use(&conn, kind, id) {
                    fail("该项已有记录使用，暂不能删除", 409)
                } else {
                    db::delete_manage(&conn, kind, id)?;
                    ok(json!({"ok": true}))
                }
            }
            _ => fail("接口不存在", 404),
        }
    } else if p == "/api/imports/bills" && m == "POST" {
        match read_upload(b) {
            Ok(bytes) => {
                let stat = import_bills(&mut conn, xlsx::parse(&bytes)?)?;
                ok(json!({"ok": true, "stat": stat}))
            }
            Err(message) => fail(message, 400),
        }
    } else if p == "/api/imports/expenses" && m == "POST" {
        match read_upload(b) {
            Ok(bytes) => {
                let stat = import_expenses(&mut conn, xlsx::parse(&bytes)?)?;
                ok(json!({"ok": true, "stat": stat}))
            }
            Err(message) => fail(message, 400),
        }
    } else if p == "/api/exports/bills" && m == "GET" {
        ok(binary(export_bills(&conn)?))
    } else if p == "/api/exports/expenses" && m == "GET" {
        ok(binary(export_expenses(&conn)?))
    } else if p == "/api/templates/bills" && m == "GET" {
        ok(binary(template_bills()?))
    } else if p == "/api/templates/expenses" && m == "GET" {
        ok(binary(template_expenses()?))
    } else {
        fail(format!("接口不存在：{} {}", m, p), 404)
    };

    Ok(resp)
}

fn binary(bytes: Vec<u8>) -> Value {
    json!({"__base64__": STANDARD.encode(bytes)})
}

fn read_upload(body: Option<&Value>) -> Result<Vec<u8>, String> {
    let data = body
        .and_then(|b| b.get("data"))
        .and_then(Value::as_str)
        .ok_or_else(|| "文件为空".to_string())?;
    let bytes = STANDARD.decode(data).map_err(|e| format!("文件解码失败：{}", e))?;
    if bytes.is_empty() {
        return Err("文件为空".to_string());
    }
    Ok(bytes)
}

pub(crate) fn import_bills(conn: &mut Connection, sheets: Sheets) -> Result<Value, String> {
    let mut summary: Option<Vec<Vec<String>>> = None;
    let mut detail: Option<Vec<Vec<String>>> = None;
    for (name, rows) in &sheets {
        if name.contains("汇总") {
            summary = Some(rows.clone());
        } else if name.contains("明细") {
            detail = Some(rows.clone());
        }
    }
    if summary.is_none() && detail.is_none() {
        let mut iter = sheets.iter().map(|(_, rows)| rows.clone());
        summary = iter.next();
        detail = iter.next();
    }

    let mut stat = json!({"bills": 0, "people": 0, "relations": 0, "skipped": 0});
    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;

    if let Some(rows) = &summary {
        if let Some((hi, cols)) = xlsx::find_header(rows, &["礼单名称", "日期"]) {
            for row in rows.iter().skip(hi + 1) {
                let name = xlsx::cell(&cols, row, "礼单名称");
                if name.is_empty() {
                    continue;
                }
                if db::bill_exists_by_name(&tx, name) {
                    stat["skipped"] = json!(stat["skipped"].as_i64().unwrap_or(0) + 1);
                    continue;
                }
                let date = xlsx::norm_date(xlsx::cell(&cols, row, "日期"));
                db::create_bill(&tx, name, &date).map_err(|e| e.to_string())?;
                stat["bills"] = json!(stat["bills"].as_i64().unwrap_or(0) + 1);
            }
        }
    }

    if let Some(rows) = &detail {
        if let Some((hi, cols)) = xlsx::find_header(rows, &["礼单", "来客", "关系", "金额"]) {
            for row in rows.iter().skip(hi + 1) {
                let bill_name = xlsx::cell(&cols, row, "礼单");
                let guest = xlsx::cell(&cols, row, "来客");
                if bill_name.is_empty() || guest.is_empty() {
                    continue;
                }
                let bill_id = match db::find_bill_by_name(&tx, bill_name).map_err(|e| e.to_string())? {
                    Some(id) => id,
                    None => {
                        let date = xlsx::norm_date(xlsx::cell(&cols, row, "日期"));
                        let id = db::create_bill(&tx, bill_name, &date).map_err(|e| e.to_string())?;
                        stat["bills"] = json!(stat["bills"].as_i64().unwrap_or(0) + 1);
                        id
                    }
                };
                let (rel_id, created) = db::get_or_create_manage(
                    &tx,
                    "relation",
                    xlsx::cell(&cols, row, "关系"),
                )
                .map_err(|e| e.to_string())?;
                if created {
                    stat["relations"] = json!(stat["relations"].as_i64().unwrap_or(0) + 1);
                }
                let amount = xlsx::norm_money(xlsx::cell(&cols, row, "金额"));
                let note = xlsx::cell(&cols, row, "备注");
                if db::income_exists(&tx, bill_id, guest, rel_id, amount, note) {
                    stat["skipped"] = json!(stat["skipped"].as_i64().unwrap_or(0) + 1);
                    continue;
                }
                db::create_person(&tx, bill_id, guest, rel_id, amount, note)
                    .map_err(|e| e.to_string())?;
                stat["people"] = json!(stat["people"].as_i64().unwrap_or(0) + 1);
            }
        }
    }

    tx.commit().map_err(|e| e.to_string())?;
    Ok(stat)
}

pub(crate) fn import_expenses(conn: &mut Connection, sheets: Sheets) -> Result<Value, String> {
    let rows = sheets
        .iter()
        .find(|(name, _)| name.contains("随礼"))
        .map(|(_, rows)| rows.clone())
        .or_else(|| sheets.first().map(|(_, rows)| rows.clone()))
        .unwrap_or_default();
    let mut stat = json!({"expenses": 0, "relations": 0, "categories": 0, "skipped": 0});
    let (hi, cols) = match xlsx::find_header(&rows, &["姓名", "日期", "金额"]) {
        Some(v) => v,
        None => return Ok(stat),
    };
    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    for row in rows.iter().skip(hi + 1) {
        let name = xlsx::cell(&cols, row, "姓名");
        if name.is_empty() {
            continue;
        }
        let date = xlsx::norm_date(xlsx::cell(&cols, row, "日期"));
        let amount = xlsx::norm_money(xlsx::cell(&cols, row, "金额"));
        let (rel_id, rel_created) =
            db::get_or_create_manage(&tx, "relation", xlsx::cell(&cols, row, "关系"))
                .map_err(|e| e.to_string())?;
        let (cate_id, cate_created) =
            db::get_or_create_manage(&tx, "category", xlsx::cell(&cols, row, "分类"))
                .map_err(|e| e.to_string())?;
        if rel_created {
            stat["relations"] = json!(stat["relations"].as_i64().unwrap_or(0) + 1);
        }
        if cate_created {
            stat["categories"] = json!(stat["categories"].as_i64().unwrap_or(0) + 1);
        }
        if db::expense_exists(&tx, name, &date, amount, rel_id, cate_id) {
            stat["skipped"] = json!(stat["skipped"].as_i64().unwrap_or(0) + 1);
            continue;
        }
        db::create_expense(&tx, name, amount, &date, rel_id, cate_id)
            .map_err(|e| e.to_string())?;
        stat["expenses"] = json!(stat["expenses"].as_i64().unwrap_or(0) + 1);
    }
    tx.commit().map_err(|e| e.to_string())?;
    Ok(stat)
}

fn header(labels: &[&str]) -> Vec<Cell> {
    labels.iter().map(|s| Cell::from(*s)).collect()
}

fn export_bills(conn: &Connection) -> Result<Vec<u8>, String> {
    let bills = db::get_bills(conn).map_err(|e| e.to_string())?;
    let people = db::get_people_for_export(conn).map_err(|e| e.to_string())?;
    let mut summary = vec![header(&["礼单名称", "日期", "人数", "金额"])];
    if let Some(arr) = bills.as_array() {
        for bill in arr {
            summary.push(vec![
                Cell::from(bill["name"].as_str().unwrap_or("")),
                Cell::from(bill["date"].as_str().unwrap_or("")),
                Cell::from(bill["people"].as_i64().unwrap_or(0)),
                Cell::from(bill["amount"].as_f64().unwrap_or(0.0)),
            ]);
        }
    }
    let mut detail = vec![header(&["礼单", "日期", "来客", "关系", "金额", "备注"])];
    for person in people {
        detail.push(vec![
            Cell::from(person["bill"].as_str().unwrap_or("")),
            Cell::from(person["date"].as_str().unwrap_or("")),
            Cell::from(person["name"].as_str().unwrap_or("")),
            Cell::from(person["relation"].as_str().unwrap_or("")),
            Cell::from(person["amount"].as_f64().unwrap_or(0.0)),
            Cell::from(person["note"].as_str().unwrap_or("")),
        ]);
    }
    xlsx::build_styled(vec![
        ("礼单汇总", summary, vec![28.0, 16.0, 10.0, 16.0], vec![3]),
        ("礼单明细", detail, vec![28.0, 16.0, 14.0, 14.0, 16.0, 30.0], vec![4]),
    ])
}

fn export_expenses(conn: &Connection) -> Result<Vec<u8>, String> {
    let rows = db::get_expenses(conn).map_err(|e| e.to_string())?;
    let mut out = vec![header(&["姓名", "日期", "分类", "关系", "金额"])];
    if let Some(arr) = rows.as_array() {
        for item in arr {
            out.push(vec![
                Cell::from(item["name"].as_str().unwrap_or("")),
                Cell::from(item["date"].as_str().unwrap_or("")),
                Cell::from(item["category"].as_str().unwrap_or("")),
                Cell::from(item["relation"].as_str().unwrap_or("")),
                Cell::from(item["amount"].as_f64().unwrap_or(0.0)),
            ]);
        }
    }
    xlsx::build_styled(vec![("随礼记录", out, vec![20.0, 16.0, 16.0, 16.0, 16.0], vec![4])])
}

fn template_bills() -> Result<Vec<u8>, String> {
    let summary = vec![
        header(&["礼单名称", "日期", "人数", "金额"]),
        vec![
            Cell::from("张三乔迁"),
            Cell::from("2026-01-01"),
            Cell::from(""),
            Cell::from(""),
        ],
    ];
    let detail = vec![
        header(&["礼单", "日期", "来客", "关系", "金额", "备注"]),
        vec![
            Cell::from("张三乔迁"),
            Cell::from("2026-01-01"),
            Cell::from("李四"),
            Cell::from("朋友"),
            Cell::from(200.0),
            Cell::from("示例行，可删除"),
        ],
    ];
    xlsx::build_styled(vec![
        ("礼单汇总", summary, vec![28.0, 16.0, 10.0, 16.0], vec![3]),
        ("礼单明细", detail, vec![28.0, 16.0, 14.0, 14.0, 16.0, 30.0], vec![4]),
    ])
}

fn template_expenses() -> Result<Vec<u8>, String> {
    let rows = vec![
        header(&["姓名", "日期", "分类", "关系", "金额"]),
        vec![
            Cell::from("王五"),
            Cell::from("2026-01-01"),
            Cell::from("结婚"),
            Cell::from("朋友"),
            Cell::from(300.0),
        ],
    ];
    xlsx::build_styled(vec![("随礼记录", rows, vec![20.0, 16.0, 16.0, 16.0, 16.0], vec![4])])
}

/// 生成一个不覆盖已有文件的路径：name.xlsx 存在时用 name (1).xlsx，依次递增。
pub(crate) fn unique_path(dir: &Path, safe_name: &str) -> PathBuf {
    let (stem, ext) = match safe_name.rfind('.') {
        Some(i) => (safe_name[..i].to_string(), safe_name[i..].to_string()),
        None => (safe_name.to_string(), String::new()),
    };
    let mut path = dir.join(safe_name);
    let mut seq = 1;
    while path.exists() {
        path = dir.join(format!("{} ({}){}", stem, seq, ext));
        seq += 1;
    }
    path
}

#[tauri::command]
pub fn save_file(app: AppHandle, name: String, data: String) -> Result<Value, String> {
    let bytes = STANDARD.decode(data).map_err(|e| format!("文件解码失败：{}", e))?;
    let safe_name = Path::new(&name)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("export.xlsx")
        .to_string();
    let dir = app
        .path()
        .download_dir()
        .unwrap_or_else(|_| app.path().app_data_dir().unwrap_or_else(|_| PathBuf::from(".")));
    let _ = fs::create_dir_all(&dir);

    let path = unique_path(&dir, &safe_name);
    fs::write(&path, bytes).map_err(|e| format!("保存失败：{}", e))?;
    Ok(json!({"ok": true, "path": path.to_string_lossy()}))
}
