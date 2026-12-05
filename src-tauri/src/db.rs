use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use rusqlite::{params, Connection, OptionalExtension, Result as SqlResult};
use serde_json::{json, Value};

#[derive(Debug)]
pub struct AppState {
    pub conn: Mutex<Connection>,
}

impl AppState {
    pub fn new(path: &Path) -> SqlResult<Self> {
        let conn = Connection::open(path)?;
        Ok(Self { conn: Mutex::new(conn) })
    }
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS relation (id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT);
CREATE TABLE IF NOT EXISTS cate (id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT);
CREATE TABLE IF NOT EXISTS gift (id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT, date TEXT);
CREATE TABLE IF NOT EXISTS income (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  gift_id INTEGER, name TEXT, amount TEXT, relation_id INTEGER, desc TEXT
);
CREATE TABLE IF NOT EXISTS expenses (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  name TEXT, amount TEXT, date TEXT, relation_id INTEGER, cate_id INTEGER
);
";

/// 首次运行把随包分发的 gift 数据库复制到应用数据目录，后续不再覆盖。
pub fn init(db_path: &Path, seed: &Path) -> Result<(), Box<dyn std::error::Error>> {
    if !db_path.exists() {
        if let Some(parent) = db_path.parent() {
            fs::create_dir_all(parent)?;
        }
        if seed.exists() {
            fs::copy(seed, db_path)?;
        }
    }
    let conn = Connection::open(db_path)?;
    conn.execute_batch(SCHEMA)?;
    Ok(())
}

fn txt(row: &rusqlite::Row<'_>, idx: usize) -> String {
    row.get::<_, Option<String>>(idx).ok().flatten().unwrap_or_default()
}

fn num(row: &rusqlite::Row<'_>, idx: usize) -> f64 {
    row.get::<_, Option<f64>>(idx).ok().flatten().unwrap_or(0.0)
}

fn integer(row: &rusqlite::Row<'_>, idx: usize) -> i64 {
    row.get::<_, Option<i64>>(idx).ok().flatten().unwrap_or(0)
}

fn date_key(value: &str) -> (i64, i64, i64) {
    let parts: Vec<&str> = value.split('-').collect();
    let parse = |i: usize| parts.get(i).and_then(|s| s.trim().parse::<i64>().ok()).unwrap_or(0);
    (parse(0), parse(1), parse(2))
}

fn scalar_i64(conn: &Connection, sql: &str) -> i64 {
    conn.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap_or(0)
}

fn scalar_f64(conn: &Connection, sql: &str) -> f64 {
    conn.query_row(sql, [], |r| r.get::<_, f64>(0)).unwrap_or(0.0)
}

pub fn get_relations(conn: &Connection) -> SqlResult<Value> {
    let mut stmt = conn.prepare("SELECT id, name FROM relation ORDER BY id")?;
    let rows = stmt.query_map([], |r| Ok(json!({"id": integer(r, 0), "name": txt(r, 1)})))?;
    Ok(Value::Array(rows.collect::<SqlResult<Vec<_>>>()?))
}

pub fn get_categories(conn: &Connection) -> SqlResult<Value> {
    let mut stmt = conn.prepare("SELECT id, name FROM cate ORDER BY id")?;
    let rows = stmt.query_map([], |r| Ok(json!({"id": integer(r, 0), "name": txt(r, 1)})))?;
    Ok(Value::Array(rows.collect::<SqlResult<Vec<_>>>()?))
}

pub fn get_bills(conn: &Connection) -> SqlResult<Value> {
    let mut totals: HashMap<i64, (i64, f64)> = HashMap::new();
    {
        let mut stmt = conn.prepare(
            "SELECT gift_id, COUNT(*), COALESCE(SUM(CAST(amount AS REAL)),0) FROM income GROUP BY gift_id",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((integer(r, 0), integer(r, 1), num(r, 2)))
        })?;
        for row in rows {
            let (gift, people, amount) = row?;
            totals.insert(gift, (people, amount));
        }
    }
    let mut out: Vec<Value> = Vec::new();
    {
        let mut stmt = conn.prepare("SELECT id, name, date FROM gift")?;
        let rows = stmt.query_map([], |r| {
            Ok(json!({"id": integer(r, 0), "name": txt(r, 1), "date": txt(r, 2)}))
        })?;
        for row in rows {
            let mut bill = row?;
            let id = bill["id"].as_i64().unwrap_or(0);
            let (people, amount) = totals.get(&id).cloned().unwrap_or((0, 0.0));
            bill["people"] = json!(people);
            bill["amount"] = json!(amount);
            out.push(bill);
        }
    }
    out.sort_by(|a, b| {
        let ka = (date_key(a["date"].as_str().unwrap_or("")), a["id"].as_i64().unwrap_or(0));
        let kb = (date_key(b["date"].as_str().unwrap_or("")), b["id"].as_i64().unwrap_or(0));
        kb.cmp(&ka)
    });
    Ok(Value::Array(out))
}

fn income_rows(conn: &Connection, extra: &str, args: &[i64]) -> SqlResult<Vec<Value>> {
    let sql = format!(
        "SELECT i.id, i.gift_id, i.name, CAST(i.amount AS REAL), i.relation_id,
                COALESCE(i.desc,''), COALESCE(g.name,''), COALESCE(r.name,'')
         FROM income i
         LEFT JOIN gift g ON g.id = i.gift_id
         LEFT JOIN relation r ON r.id = i.relation_id
         {} ORDER BY i.id DESC",
        extra
    );
    let mut stmt = conn.prepare(&sql)?;
    let params = rusqlite::params_from_iter(args.iter());
    let rows = stmt.query_map(params, |r| {
        Ok(json!({
            "id": integer(r, 0),
            "gift_id": integer(r, 1),
            "bill_id": integer(r, 1),
            "name": txt(r, 2),
            "relation_id": integer(r, 4),
            "amount": num(r, 3),
            "note": txt(r, 5),
            "bill": txt(r, 6),
            "relation": txt(r, 7)
        }))
    })?;
    Ok(rows.collect::<SqlResult<Vec<_>>>()?)
}

pub fn get_people(conn: &Connection) -> SqlResult<Value> {
    Ok(Value::Array(income_rows(conn, "", &[])?))
}

pub fn get_expenses(conn: &Connection) -> SqlResult<Value> {
    let mut stmt = conn.prepare(
        "SELECT e.id, e.name, CAST(e.amount AS REAL), e.date, e.relation_id, e.cate_id,
                COALESCE(r.name,''), COALESCE(c.name,'')
         FROM expenses e
         LEFT JOIN relation r ON r.id = e.relation_id
         LEFT JOIN cate c ON c.id = e.cate_id",
    )?;
    let mut out: Vec<Value> = Vec::new();
    let rows = stmt.query_map([], |r| {
        Ok(json!({
            "id": integer(r, 0),
            "name": txt(r, 1),
            "amount": num(r, 2),
            "date": txt(r, 3),
            "relation_id": integer(r, 4),
            "cate_id": integer(r, 5),
            "relation": txt(r, 6),
            "category": txt(r, 7)
        }))
    })?;
    for row in rows {
        out.push(row?);
    }
    out.sort_by(|a, b| {
        let ka = (date_key(a["date"].as_str().unwrap_or("")), a["id"].as_i64().unwrap_or(0));
        let kb = (date_key(b["date"].as_str().unwrap_or("")), b["id"].as_i64().unwrap_or(0));
        kb.cmp(&ka)
    });
    Ok(Value::Array(out))
}

pub fn get_dashboard_page(conn: &Connection) -> SqlResult<Value> {
    let bills = get_bills(conn)?;
    let expenses = get_expenses(conn)?;
    let income = scalar_f64(conn, "SELECT COALESCE(SUM(CAST(amount AS REAL)),0) FROM income");
    let out = scalar_f64(conn, "SELECT COALESCE(SUM(CAST(amount AS REAL)),0) FROM expenses");
    let people = scalar_i64(conn, "SELECT COUNT(*) FROM income");
    let expense_count = scalar_i64(conn, "SELECT COUNT(*) FROM expenses");
    let bill_count = bills.as_array().map(|a| a.len()).unwrap_or(0);
    let latest_bill_date = bills
        .as_array()
        .and_then(|a| a.first())
        .and_then(|b| b["date"].as_str())
        .unwrap_or("")
        .to_string();
    Ok(json!({
        "summary": {
            "income": income,
            "people": people,
            "out": out,
            "expenseCount": expense_count,
            "billCount": bill_count,
            "latestBillDate": latest_bill_date,
            "net": income - out
        },
        "bills": bills.as_array().map(|a| Value::Array(a.iter().take(5).cloned().collect())).unwrap_or(json!([])),
        "expenses": expenses.as_array().map(|a| Value::Array(a.iter().take(5).cloned().collect())).unwrap_or(json!([])),
        "relations": get_relations(conn)?,
        "categories": get_categories(conn)?
    }))
}

pub fn get_bills_page(conn: &Connection) -> SqlResult<Value> {
    Ok(json!({"bills": get_bills(conn)?, "relations": get_relations(conn)?}))
}

pub fn get_expenses_page(conn: &Connection) -> SqlResult<Value> {
    Ok(json!({
        "expenses": get_expenses(conn)?,
        "relations": get_relations(conn)?,
        "categories": get_categories(conn)?
    }))
}

pub fn get_stats_page(conn: &Connection) -> SqlResult<Value> {
    let relations = get_relations(conn)?;
    let categories = get_categories(conn)?;
    let income_by = sum_by(conn, "income", "relation_id");
    let out_rel = sum_by(conn, "expenses", "relation_id");
    let out_cate = sum_by(conn, "expenses", "cate_id");
    let total_in = scalar_f64(conn, "SELECT COALESCE(SUM(CAST(amount AS REAL)),0) FROM income");
    let total_out = scalar_f64(conn, "SELECT COALESCE(SUM(CAST(amount AS REAL)),0) FROM expenses");

    let pairs = |rows: &Value, sums: &HashMap<i64, f64>| -> Value {
        let mut out = Vec::new();
        if let Some(arr) = rows.as_array() {
            for row in arr {
                out.push(json!([
                    row["name"].as_str().unwrap_or(""),
                    sums.get(&row["id"].as_i64().unwrap_or(0)).copied().unwrap_or(0.0)
                ]));
            }
        }
        Value::Array(out)
    };

    Ok(json!({
        "summary": {"income": total_in, "out": total_out, "net": total_in - total_out},
        "incomeByRelation": pairs(&relations, &income_by),
        "outByRelation": pairs(&relations, &out_rel),
        "outByCategory": pairs(&categories, &out_cate),
        "relations": relations,
        "categories": categories
    }))
}

fn sum_by(conn: &Connection, table: &str, col: &str) -> HashMap<i64, f64> {
    let mut out = HashMap::new();
    let sql = format!(
        "SELECT {}, COALESCE(SUM(CAST(amount AS REAL)),0) FROM {} GROUP BY {}",
        col, table, col
    );
    if let Ok(mut stmt) = conn.prepare(&sql) {
        if let Ok(rows) = stmt.query_map([], |r| Ok((integer(r, 0), num(r, 1)))) {
            for row in rows.flatten() {
                out.insert(row.0, row.1);
            }
        }
    }
    out
}

pub fn bill_exists(conn: &Connection, id: i64) -> bool {
    conn.query_row("SELECT 1 FROM gift WHERE id=?1", params![id], |_| Ok(()))
        .is_ok()
}

pub fn get_bill_page(conn: &Connection, id: i64) -> SqlResult<Option<Value>> {
    let mut stmt = conn.prepare("SELECT id, name, date FROM gift WHERE id=?1")?;
    let bill = stmt
        .query_map(params![id], |r| {
            Ok(json!({"id": integer(r, 0), "name": txt(r, 1), "date": txt(r, 2)}))
        })?
        .next()
        .transpose()?;
    match bill {
        None => Ok(None),
        Some(bill) => {
            let mut stmt = conn.prepare("SELECT id, name FROM gift ORDER BY id")?;
            let options = stmt
                .query_map([], |r| Ok(json!({"id": integer(r, 0), "name": txt(r, 1)})))?
                .collect::<SqlResult<Vec<_>>>()?;
            Ok(Some(json!({
                "bill": bill,
                "people": Value::Array(income_rows(conn, "WHERE i.gift_id = ?1", &[id])?),
                "relations": get_relations(conn)?,
                "billOptions": Value::Array(options)
            })))
        }
    }
}

pub fn get_people_by_bill(conn: &Connection, id: i64) -> SqlResult<Option<Value>> {
    if !bill_exists(conn, id) {
        return Ok(None);
    }
    Ok(Some(Value::Array(income_rows(conn, "WHERE i.gift_id = ?1", &[id])?)))
}

pub fn get_person(conn: &Connection, id: i64) -> SqlResult<Option<Value>> {
    Ok(income_rows(conn, "WHERE i.id = ?1", &[id])?.into_iter().next())
}

pub fn get_expense(conn: &Connection, id: i64) -> SqlResult<Option<Value>> {
    let expenses = get_expenses(conn)?;
    Ok(expenses
        .as_array()
        .and_then(|arr| arr.iter().find(|x| x["id"].as_i64() == Some(id)))
        .cloned())
}

pub fn create_bill(conn: &Connection, name: &str, date: &str) -> SqlResult<i64> {
    conn.execute("INSERT INTO gift(name, date) VALUES(?1, ?2)", params![name, date])?;
    Ok(conn.last_insert_rowid())
}

pub fn update_bill(conn: &Connection, id: i64, name: &str, date: &str) -> SqlResult<()> {
    conn.execute("UPDATE gift SET name=?1, date=?2 WHERE id=?3", params![name, date, id])?;
    Ok(())
}

pub fn delete_bill(conn: &Connection, id: i64) -> SqlResult<()> {
    let tx = conn.unchecked_transaction()?;
    tx.execute("DELETE FROM income WHERE gift_id=?1", params![id])?;
    tx.execute("DELETE FROM gift WHERE id=?1", params![id])?;
    tx.commit()
}

pub fn create_person(conn: &Connection, bill: i64, name: &str, rel: i64, amount: f64, note: &str) -> SqlResult<i64> {
    let rel = if rel == 0 { None } else { Some(rel) };
    conn.execute(
        "INSERT INTO income(gift_id, name, amount, relation_id, desc) VALUES(?1,?2,?3,?4,?5)",
        params![bill, name, amount.to_string(), rel, note],
    )?;
    Ok(conn.last_insert_rowid())
}

pub fn update_person(conn: &Connection, id: i64, bill: i64, name: &str, rel: i64, amount: f64, note: &str) -> SqlResult<()> {
    let rel = if rel == 0 { None } else { Some(rel) };
    conn.execute(
        "UPDATE income SET gift_id=?1, name=?2, amount=?3, relation_id=?4, desc=?5 WHERE id=?6",
        params![bill, name, amount.to_string(), rel, note, id],
    )?;
    Ok(())
}

pub fn delete_person(conn: &Connection, id: i64) -> SqlResult<()> {
    conn.execute("DELETE FROM income WHERE id=?1", params![id])?;
    Ok(())
}

pub fn create_expense(conn: &Connection, name: &str, amount: f64, date: &str, rel: i64, cate: i64) -> SqlResult<i64> {
    conn.execute(
        "INSERT INTO expenses(name, amount, date, relation_id, cate_id) VALUES(?1,?2,?3,?4,?5)",
        params![name, amount.to_string(), date, if rel == 0 { None } else { Some(rel) }, if cate == 0 { None } else { Some(cate) }],
    )?;
    Ok(conn.last_insert_rowid())
}

pub fn update_expense(conn: &Connection, id: i64, name: &str, amount: f64, date: &str, rel: i64, cate: i64) -> SqlResult<()> {
    conn.execute(
        "UPDATE expenses SET name=?1, amount=?2, date=?3, relation_id=?4, cate_id=?5 WHERE id=?6",
        params![name, amount.to_string(), date, if rel == 0 { None } else { Some(rel) }, if cate == 0 { None } else { Some(cate) }, id],
    )?;
    Ok(())
}

pub fn delete_expense(conn: &Connection, id: i64) -> SqlResult<()> {
    conn.execute("DELETE FROM expenses WHERE id=?1", params![id])?;
    Ok(())
}

fn manage_table(kind: &str) -> &'static str {
    if kind == "relation" { "relation" } else { "cate" }
}

pub fn get_manage(conn: &Connection, kind: &str) -> SqlResult<Value> {
    let table = manage_table(kind);
    let mut stmt = conn.prepare(&format!("SELECT id, name FROM {} ORDER BY id", table))?;
    let rows = stmt.query_map([], |r| Ok(json!({"id": integer(r, 0), "name": txt(r, 1)})))?;
    Ok(Value::Array(rows.collect::<SqlResult<Vec<_>>>()?))
}

pub fn add_manage(conn: &Connection, kind: &str, name: &str) -> SqlResult<i64> {
    let table = manage_table(kind);
    if let Ok(Some(id)) = conn.query_row(
        &format!("SELECT id FROM {} WHERE name=?1", table),
        params![name],
        |r| r.get::<_, i64>(0),
    ).optional() {
        return Ok(id);
    }
    conn.execute(&format!("INSERT INTO {}(name) VALUES(?1)", table), params![name])?;
    Ok(conn.last_insert_rowid())
}

pub fn get_or_create_manage(conn: &Connection, kind: &str, name: &str) -> SqlResult<(i64, bool)> {
    let table = manage_table(kind);
    if name.is_empty() {
        return Ok((0, false));
    }
    if let Ok(Some(id)) = conn.query_row(
        &format!("SELECT id FROM {} WHERE name=?1", table),
        params![name],
        |r| r.get::<_, i64>(0),
    ).optional() {
        return Ok((id, false));
    }
    conn.execute(&format!("INSERT INTO {}(name) VALUES(?1)", table), params![name])?;
    Ok((conn.last_insert_rowid(), true))
}

pub fn update_manage(conn: &Connection, kind: &str, id: i64, name: &str) -> SqlResult<()> {
    conn.execute(
        &format!("UPDATE {} SET name=?1 WHERE id=?2", manage_table(kind)),
        params![name, id],
    )?;
    Ok(())
}

pub fn manage_in_use(conn: &Connection, kind: &str, id: i64) -> bool {
    let sql = if kind == "relation" {
        "SELECT 1 FROM income WHERE relation_id=?1 UNION ALL SELECT 1 FROM expenses WHERE relation_id=?1 LIMIT 1"
    } else {
        "SELECT 1 FROM expenses WHERE cate_id=?1 LIMIT 1"
    };
    conn.query_row(sql, params![id], |_| Ok(())).is_ok()
}

pub fn delete_manage(conn: &Connection, kind: &str, id: i64) -> SqlResult<()> {
    conn.execute(
        &format!("DELETE FROM {} WHERE id=?1", manage_table(kind)),
        params![id],
    )?;
    Ok(())
}

pub fn bill_exists_by_name(conn: &Connection, name: &str) -> bool {
    conn.query_row("SELECT 1 FROM gift WHERE name=?1", params![name], |_| Ok(()))
        .is_ok()
}

pub fn find_bill_by_name(conn: &Connection, name: &str) -> SqlResult<Option<i64>> {
    conn.query_row("SELECT id FROM gift WHERE name=?1", params![name], |r| r.get::<_, i64>(0))
        .optional()
}

pub fn income_exists(conn: &Connection, bill: i64, name: &str, rel: i64, amount: f64, note: &str) -> bool {
    conn.query_row(
        "SELECT 1 FROM income WHERE gift_id=?1 AND name=?2 AND relation_id IS ?3
         AND CAST(amount AS REAL)=?4 AND COALESCE(desc,'')=?5 LIMIT 1",
        params![bill, name, if rel == 0 { None } else { Some(rel) }, amount, note],
        |_| Ok(()),
    ).is_ok()
}

pub fn expense_exists(conn: &Connection, name: &str, date: &str, amount: f64, rel: i64, cate: i64) -> bool {
    conn.query_row(
        "SELECT 1 FROM expenses WHERE name=?1 AND date=?2 AND CAST(amount AS REAL)=?3
         AND relation_id IS ?4 AND cate_id IS ?5 LIMIT 1",
        params![name, date, amount, if rel == 0 { None } else { Some(rel) }, if cate == 0 { None } else { Some(cate) }],
        |_| Ok(()),
    ).is_ok()
}

/// 导出明细：日期倒序、礼单 id 倒序、明细 id 升序。
pub fn get_people_for_export(conn: &Connection) -> SqlResult<Vec<Value>> {
    let bills = get_bills(conn)?;
    let mut rank = HashMap::new();
    let mut by_id = HashMap::new();
    if let Some(arr) = bills.as_array() {
        for (i, bill) in arr.iter().enumerate() {
            let id = bill["id"].as_i64().unwrap_or(0);
            rank.insert(id, i);
            by_id.insert(id, bill.clone());
        }
    }
    let mut rows = match get_people(conn)? {
        Value::Array(a) => a,
        _ => Vec::new(),
    };
    for row in &mut rows {
        let bill_id = row["bill_id"].as_i64().unwrap_or(0);
        if let Some(bill) = by_id.get(&bill_id) {
            row["date"] = bill["date"].clone();
        } else {
            row["date"] = json!("");
        }
        row["_rank"] = json!(rank.get(&bill_id).copied().unwrap_or(usize::MAX));
    }
    rows.sort_by(|a, b| {
        let ka = (a["_rank"].as_u64().unwrap_or(usize::MAX as u64), a["id"].as_i64().unwrap_or(0));
        let kb = (b["_rank"].as_u64().unwrap_or(usize::MAX as u64), b["id"].as_i64().unwrap_or(0));
        ka.cmp(&kb)
    });
    for row in &mut rows {
        if let Some(obj) = row.as_object_mut() {
            obj.remove("_rank");
        }
    }
    Ok(rows)
}

pub fn db_path(app_data_dir: &Path) -> PathBuf {
    app_data_dir.join("gift")
}
