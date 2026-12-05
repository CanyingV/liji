mod api;
mod db;
mod xlsx;

use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            let db_path = db::db_path(&data_dir);
            let seed = app.path().resource_dir()?.join("resources").join("gift");
            db::init(&db_path, &seed)?;
            app.manage(db::AppState::new(&db_path)?);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            api::get_dashboard,
            api::get_stats,
            api::get_bills,
            api::get_bill,
            api::get_expenses,
            api::create_bill,
            api::update_bill,
            api::delete_bill,
            api::create_person,
            api::update_person,
            api::delete_person,
            api::create_expense,
            api::update_expense,
            api::delete_expense,
            api::add_manage,
            api::update_manage,
            api::delete_manage,
            api::import_bills,
            api::import_expenses,
            api::export_bills,
            api::export_expenses,
            api::download_template,
        ])
        .run(tauri::generate_context!())
        .expect("礼记启动失败");
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_state() -> (std::path::PathBuf, db::AppState) {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("liji-test-{}", nonce));
        std::fs::create_dir_all(&dir).unwrap();
        let path = db::db_path(&dir);
        let seed = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("resources")
            .join("gift");
        db::init(&path, &seed).unwrap();
        let state = db::AppState::new(&path).unwrap();
        (dir, state)
    }

    #[test]
    fn seed_database_and_queries() {
        let (dir, state) = temp_state();
        let conn = state.conn.lock().unwrap();
        let dashboard = db::get_dashboard_page(&conn).unwrap();
        assert!(dashboard["summary"].is_object());
        assert!(dashboard["bills"].is_array());
        assert!(db::get_bills(&conn).unwrap().is_array());
        assert!(db::get_expenses_page(&conn).unwrap()["expenses"].is_array());
        assert!(db::get_stats_page(&conn).unwrap()["summary"].is_object());
        drop(conn);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn import_expenses_writes_rows_and_stats() {
        let (_dir, state) = temp_state();
        let bytes = xlsx::build(vec![(
            "随礼记录",
            vec![
                vec![
                    xlsx::Cell::from("姓名"),
                    xlsx::Cell::from("日期"),
                    xlsx::Cell::from("分类"),
                    xlsx::Cell::from("关系"),
                    xlsx::Cell::from("金额"),
                ],
                vec![
                    xlsx::Cell::from("测试随礼人"),
                    xlsx::Cell::from("2026/12/5"),
                    xlsx::Cell::from("测试分类"),
                    xlsx::Cell::from("测试关系"),
                    xlsx::Cell::from(888.0),
                ],
            ],
        )])
        .unwrap();
        let sheets = xlsx::parse(&bytes).unwrap();
        let mut conn = state.conn.lock().unwrap();
        let stat = api::import_expenses_rows(&mut conn, sheets).unwrap();
        assert_eq!(stat["expenses"], 1);
        assert_eq!(stat["relations"], 1);
        assert_eq!(stat["categories"], 1);
        assert_eq!(stat["skipped"], 0);
        let names: Vec<String> = db::get_expenses(&conn)
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["name"].as_str().unwrap_or("").to_string())
            .collect();
        assert!(names.iter().any(|n| n == "测试随礼人"));
    }

    #[test]
    fn import_bills_writes_rows_and_stats() {
        let (_dir, state) = temp_state();
        let bytes = xlsx::build(vec![
            (
                "礼单明细",
                vec![
                    vec![
                        xlsx::Cell::from("礼单"),
                        xlsx::Cell::from("来客"),
                        xlsx::Cell::from("关系"),
                        xlsx::Cell::from("金额"),
                        xlsx::Cell::from("备注"),
                    ],
                    vec![
                        xlsx::Cell::from("测试礼单"),
                        xlsx::Cell::from("测试来客"),
                        xlsx::Cell::from("亲戚"),
                        xlsx::Cell::from(666.0),
                        xlsx::Cell::from("测试备注"),
                    ],
                ],
            ),
        ])
        .unwrap();
        let sheets = xlsx::parse(&bytes).unwrap();
        let mut conn = state.conn.lock().unwrap();
        let stat = api::import_bills_rows(&mut conn, sheets).unwrap();
        assert_eq!(stat["people"], 1);
        assert_eq!(stat["bills"], 1);
        assert_eq!(stat["skipped"], 0);
        let bills = crate::db::get_bills(&conn).unwrap();
        assert!(bills
            .as_array()
            .unwrap()
            .iter()
            .any(|b| b["name"].as_str() == Some("测试礼单")));
    }

    #[test]
    fn export_never_overwrites_existing_files() {
        let dir = std::env::temp_dir().join(format!(
            "liji-export-test-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(
            crate::api::unique_path(&dir, "礼单.xlsx").file_name().unwrap().to_str().unwrap(),
            "礼单.xlsx"
        );
        std::fs::write(dir.join("礼单.xlsx"), b"old").unwrap();
        assert_eq!(
            crate::api::unique_path(&dir, "礼单.xlsx").file_name().unwrap().to_str().unwrap(),
            "礼单 (1).xlsx"
        );
        std::fs::write(dir.join("礼单 (1).xlsx"), b"old").unwrap();
        assert_eq!(
            crate::api::unique_path(&dir, "礼单.xlsx").file_name().unwrap().to_str().unwrap(),
            "礼单 (2).xlsx"
        );
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn xlsx_build_parse_and_normalizers() {
        let bytes = xlsx::build(vec![(
            "测试",
            vec![
                vec![xlsx::Cell::from("姓名"), xlsx::Cell::from("金额")],
                vec![xlsx::Cell::from("张三"), xlsx::Cell::from(200.0)],
            ],
        )])
        .unwrap();
        let sheets = xlsx::parse(&bytes).unwrap();
        assert_eq!(sheets[0].0, "测试");
        assert_eq!(sheets[0].1[0][0], "姓名");
        assert_eq!(xlsx::norm_date("2026/1/2"), "2026-01-02");
        assert_eq!(xlsx::norm_money("¥1,200.50"), 1200.5);
    }
}
