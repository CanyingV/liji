use std::fs;
use std::path::{Path, PathBuf};

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use rusqlite::Connection;
use serde_json::{json, Value};
use tauri::{AppHandle, Manager, State};

use crate::db::{self, AppState};
use crate::xlsx::{self, Cell, Sheets};

type CmdResult<T> = Result<T, String>;

fn not_found(what: &str) -> String {
    format!("{}不存在", what)
}

fn require_text(value: String, label: &str) -> CmdResult<String> {
    let trimmed = value.trim().to_string();
    if trimmed.is_empty() {
        Err(format!("{}不能为空", label))
    } else {
        Ok(trimmed)
    }
}

/* ---------- 查询命令 ---------- */

#[tauri::command]
pub fn get_dashboard(state: State<'_, AppState>) -> CmdResult<Value> {
    let conn = state.conn.lock().map_err(|_| "数据库锁失败".to_string())?;
    Ok(db::get_dashboard_page(&conn).map_err(|e| e.to_string())?)
}

#[tauri::command]
pub fn get_stats(state: State<'_, AppState>) -> CmdResult<Value> {
    let conn = state.conn.lock().map_err(|_| "数据库锁失败".to_string())?;
    Ok(db::get_stats_page(&conn).map_err(|e| e.to_string())?)
}

#[tauri::command]
pub fn get_bills(state: State<'_, AppState>) -> CmdResult<Value> {
    let conn = state.conn.lock().map_err(|_| "数据库锁失败".to_string())?;
    Ok(db::get_bills_page(&conn).map_err(|e| e.to_string())?)
}

#[tauri::command]
pub fn get_bill(id: i64, state: State<'_, AppState>) -> CmdResult<Value> {
    let conn = state.conn.lock().map_err(|_| "数据库锁失败".to_string())?;
    db::get_bill_page(&conn, id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| not_found("礼单"))
}

#[tauri::command]
pub fn get_expenses(state: State<'_, AppState>) -> CmdResult<Value> {
    let conn = state.conn.lock().map_err(|_| "数据库锁失败".to_string())?;
    Ok(db::get_expenses_page(&conn).map_err(|e| e.to_string())?)
}

/* ---------- 礼单 / 明细 / 随礼变更命令 ---------- */

#[tauri::command]
pub fn create_bill(name: String, date: String, state: State<'_, AppState>) -> CmdResult<i64> {
    let name = require_text(name, "礼单名称")?;
    let conn = state.conn.lock().map_err(|_| "数据库锁失败".to_string())?;
    Ok(db::create_bill(&conn, &name, &date).map_err(|e| e.to_string())?)
}

#[tauri::command]
pub fn update_bill(id: i64, name: String, date: String, state: State<'_, AppState>) -> CmdResult<()> {
    let name = require_text(name, "礼单名称")?;
    let conn = state.conn.lock().map_err(|_| "数据库锁失败".to_string())?;
    if !db::bill_exists(&conn, id) {
        return Err(not_found("礼单"));
    }
    db::update_bill(&conn, id, &name, &date).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn delete_bill(id: i64, state: State<'_, AppState>) -> CmdResult<()> {
    let conn = state.conn.lock().map_err(|_| "数据库锁失败".to_string())?;
    if !db::bill_exists(&conn, id) {
        return Err(not_found("礼单"));
    }
    db::delete_bill(&conn, id).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn create_person(
    bill_id: i64,
    name: String,
    relation_id: i64,
    amount: f64,
    note: String,
    state: State<'_, AppState>,
) -> CmdResult<i64> {
    let name = require_text(name, "姓名")?;
    let conn = state.conn.lock().map_err(|_| "数据库锁失败".to_string())?;
    if !db::bill_exists(&conn, bill_id) {
        return Err(not_found("礼单"));
    }
    Ok(db::create_person(&conn, bill_id, &name, relation_id, amount, &note)
        .map_err(|e| e.to_string())?)
}

#[tauri::command]
pub fn update_person(
    id: i64,
    bill_id: i64,
    name: String,
    relation_id: i64,
    amount: f64,
    note: String,
    state: State<'_, AppState>,
) -> CmdResult<()> {
    let name = require_text(name, "姓名")?;
    let conn = state.conn.lock().map_err(|_| "数据库锁失败".to_string())?;
    if db::get_person(&conn, id).map_err(|e| e.to_string())?.is_none() {
        return Err(not_found("记录"));
    }
    db::update_person(&conn, id, bill_id, &name, relation_id, amount, &note)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn delete_person(id: i64, state: State<'_, AppState>) -> CmdResult<()> {
    let conn = state.conn.lock().map_err(|_| "数据库锁失败".to_string())?;
    db::delete_person(&conn, id).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn create_expense(
    name: String,
    amount: f64,
    date: String,
    relation_id: i64,
    cate_id: i64,
    state: State<'_, AppState>,
) -> CmdResult<i64> {
    let name = require_text(name, "姓名")?;
    let conn = state.conn.lock().map_err(|_| "数据库锁失败".to_string())?;
    Ok(db::create_expense(&conn, &name, amount, &date, relation_id, cate_id)
        .map_err(|e| e.to_string())?)
}

#[tauri::command]
pub fn update_expense(
    id: i64,
    name: String,
    amount: f64,
    date: String,
    relation_id: i64,
    cate_id: i64,
    state: State<'_, AppState>,
) -> CmdResult<()> {
    let name = require_text(name, "姓名")?;
    let conn = state.conn.lock().map_err(|_| "数据库锁失败".to_string())?;
    if db::get_expense(&conn, id).map_err(|e| e.to_string())?.is_none() {
        return Err(not_found("记录"));
    }
    db::update_expense(&conn, id, &name, amount, &date, relation_id, cate_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn delete_expense(id: i64, state: State<'_, AppState>) -> CmdResult<()> {
    let conn = state.conn.lock().map_err(|_| "数据库锁失败".to_string())?;
    db::delete_expense(&conn, id).map_err(|e| e.to_string())
}

/* ---------- 关系 / 分类管理命令 ---------- */

fn check_kind(kind: &str) -> CmdResult<&'static str> {
    match kind {
        "relation" => Ok("relation"),
        "category" => Ok("category"),
        _ => Err("未知的管理类型".to_string()),
    }
}

#[tauri::command]
pub fn add_manage(kind: String, name: String, state: State<'_, AppState>) -> CmdResult<i64> {
    let kind = check_kind(&kind)?;
    let name = require_text(name, "名称")?;
    let conn = state.conn.lock().map_err(|_| "数据库锁失败".to_string())?;
    Ok(db::add_manage(&conn, kind, &name).map_err(|e| e.to_string())?)
}

#[tauri::command]
pub fn update_manage(
    kind: String,
    id: i64,
    name: String,
    state: State<'_, AppState>,
) -> CmdResult<()> {
    let kind = check_kind(&kind)?;
    let name = require_text(name, "名称")?;
    let conn = state.conn.lock().map_err(|_| "数据库锁失败".to_string())?;
    db::update_manage(&conn, kind, id, &name).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn delete_manage(kind: String, id: i64, state: State<'_, AppState>) -> CmdResult<()> {
    let kind = check_kind(&kind)?;
    let conn = state.conn.lock().map_err(|_| "数据库锁失败".to_string())?;
    if db::manage_in_use(&conn, kind, id) {
        return Err("该项已有记录使用，暂不能删除".to_string());
    }
    db::delete_manage(&conn, kind, id).map_err(|e| e.to_string())
}

/* ---------- 导入导出命令 ---------- */

fn decode_upload(data: &str) -> CmdResult<Vec<u8>> {
    let bytes = STANDARD.decode(data).map_err(|e| format!("文件解码失败：{}", e))?;
    if bytes.is_empty() {
        return Err("文件为空".to_string());
    }
    Ok(bytes)
}

#[tauri::command]
pub fn import_bills(data: String, state: State<'_, AppState>) -> CmdResult<Value> {
    let bytes = decode_upload(&data)?;
    let sheets = xlsx::parse(&bytes).map_err(|e| e.to_string())?;
    let mut conn = state.conn.lock().map_err(|_| "数据库锁失败".to_string())?;
    import_bills_rows(&mut conn, sheets)
}

#[tauri::command]
pub fn import_expenses(data: String, state: State<'_, AppState>) -> CmdResult<Value> {
    let bytes = decode_upload(&data)?;
    let sheets = xlsx::parse(&bytes).map_err(|e| e.to_string())?;
    let mut conn = state.conn.lock().map_err(|_| "数据库锁失败".to_string())?;
    import_expenses_rows(&mut conn, sheets)
}

/// 导出文件由后端直接写入下载目录，避免 base64 往返和前端手工转码。
fn save_download(app: &AppHandle, name: &str, bytes: &[u8]) -> CmdResult<String> {
    let dir = app
        .path()
        .download_dir()
        .or_else(|_| app.path().app_data_dir())
        .unwrap_or_else(|_| PathBuf::from("."));
    let _ = fs::create_dir_all(&dir);
    let path = unique_path(&dir, name);
    fs::write(&path, bytes).map_err(|e| format!("保存失败：{}", e))?;
    Ok(path.to_string_lossy().into_owned())
}

#[tauri::command]
pub fn export_bills(app: AppHandle, state: State<'_, AppState>) -> CmdResult<String> {
    let bytes = {
        let conn = state.conn.lock().map_err(|_| "数据库锁失败".to_string())?;
        build_bills_xlsx(&conn)?
    };
    save_download(&app, "礼单.xlsx", &bytes)
}

#[tauri::command]
pub fn export_expenses(app: AppHandle, state: State<'_, AppState>) -> CmdResult<String> {
    let bytes = {
        let conn = state.conn.lock().map_err(|_| "数据库锁失败".to_string())?;
        build_expenses_xlsx(&conn)?
    };
    save_download(&app, "随礼.xlsx", &bytes)
}

#[tauri::command]
pub fn download_template(app: AppHandle, kind: String) -> CmdResult<String> {
    match kind.as_str() {
        "bills" => save_download(&app, "礼单模板.xlsx", &template_bills()?),
        "expenses" => save_download(&app, "随礼模板.xlsx", &template_expenses()?),
        _ => Err("未知模板类型".to_string()),
    }
}

/* ---------- 导入解析逻辑 ---------- */

pub(crate) fn import_bills_rows(conn: &mut Connection, sheets: Sheets) -> Result<Value, String> {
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

pub(crate) fn import_expenses_rows(conn: &mut Connection, sheets: Sheets) -> Result<Value, String> {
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

/* ---------- XLSX 生成 ---------- */

fn header(labels: &[&str]) -> Vec<Cell> {
    labels.iter().map(|s| Cell::from(*s)).collect()
}

fn build_bills_xlsx(conn: &Connection) -> Result<Vec<u8>, String> {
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

fn build_expenses_xlsx(conn: &Connection) -> Result<Vec<u8>, String> {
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
