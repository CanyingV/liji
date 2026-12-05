use std::collections::HashMap;
use std::io::Cursor;

use calamine::{open_workbook_auto_from_rs, Reader};
use rust_xlsxwriter::{Color, Format, FormatAlign, FormatPattern, Workbook};

pub type Sheets = Vec<(String, Vec<Vec<String>>)>;

#[derive(Clone)]
pub enum Cell {
    Text(String),
    Number(f64),
}

impl From<&str> for Cell {
    fn from(value: &str) -> Self {
        Cell::Text(value.to_string())
    }
}

impl From<String> for Cell {
    fn from(value: String) -> Self {
        Cell::Text(value)
    }
}

impl From<f64> for Cell {
    fn from(value: f64) -> Self {
        Cell::Number(value)
    }
}

impl From<i64> for Cell {
    fn from(value: i64) -> Self {
        Cell::Number(value as f64)
    }
}

pub fn parse(data: &[u8]) -> Result<Sheets, String> {
    let mut workbook = open_workbook_auto_from_rs(Cursor::new(data.to_vec()))
        .map_err(|e| format!("无法打开 Excel：{}", e))?;
    let names = workbook.sheet_names().to_vec();
    let mut out: Sheets = Vec::new();
    for name in names {
        let range = workbook
            .worksheet_range(&name)
            .map_err(|e| format!("无法读取工作表 {}：{}", name, e))?;
        let mut rows = Vec::new();
        for row in range.rows() {
            let cells: Vec<String> = row.iter().map(|c| c.to_string()).collect();
            if cells.iter().any(|c| !c.trim().is_empty()) {
                rows.push(cells);
            }
        }
        out.push((name, rows));
    }
    Ok(out)
}

/// 带样式的构建：表头绿底白字加粗居中、金额列货币格式、指定列宽。
/// header_cols 表示哪些列是金额列（用 ¥#,##0.00 格式），widths 为每列宽度。
pub fn build_styled(
    sheets: Vec<(&str, Vec<Vec<Cell>>, Vec<f64>, Vec<u16>)>,
) -> Result<Vec<u8>, String> {
    let mut workbook = Workbook::new();
    let header_fmt = Format::new()
        .set_bold()
        .set_font_color(Color::White)
        .set_background_color(Color::RGB(0x2F_7A_63))
        .set_pattern(FormatPattern::Solid)
        .set_align(FormatAlign::Center);
    let money_fmt = Format::new().set_num_format("¥#,##0.00");

    for (name, rows, widths, money_cols) in sheets {
        let worksheet = workbook.add_worksheet();
        worksheet.set_name(name).map_err(|e| e.to_string())?;
        for (col, width) in widths.iter().enumerate() {
            worksheet
                .set_column_width(col as u16, *width)
                .map_err(|e| e.to_string())?;
        }
        for (row_idx, row) in rows.iter().enumerate() {
            let is_header = row_idx == 0;
            for (col_idx, cell) in row.iter().enumerate() {
                let is_money = !is_header && money_cols.contains(&(col_idx as u16));
                if is_header {
                    match cell {
                        Cell::Text(s) => {
                            worksheet
                                .write_string_with_format(row_idx as u32, col_idx as u16, s, &header_fmt)
                                .map_err(|e| e.to_string())?;
                        }
                        Cell::Number(n) => {
                            worksheet
                                .write_number_with_format(row_idx as u32, col_idx as u16, *n, &header_fmt)
                                .map_err(|e| e.to_string())?;
                        }
                    }
                } else {
                    match cell {
                        Cell::Text(s) => {
                            worksheet
                                .write_string(row_idx as u32, col_idx as u16, s)
                                .map_err(|e| e.to_string())?;
                        }
                        Cell::Number(n) => {
                            if is_money {
                                worksheet
                                    .write_number_with_format(row_idx as u32, col_idx as u16, *n, &money_fmt)
                                    .map_err(|e| e.to_string())?;
                            } else {
                                worksheet
                                    .write_number(row_idx as u32, col_idx as u16, *n)
                                    .map_err(|e| e.to_string())?;
                            }
                        }
                    }
                }
            }
        }
    }
    workbook.save_to_buffer().map_err(|e| e.to_string())
}

#[cfg(test)]
pub fn build(sheets: Vec<(&str, Vec<Vec<Cell>>)>) -> Result<Vec<u8>, String> {
    let styled = sheets
        .into_iter()
        .map(|(name, rows)| {
            let cols = rows.iter().map(|r| r.len()).max().unwrap_or(0);
            (name, rows, vec![16.0; cols], vec![])
        })
        .collect();
    build_styled(styled)
}

pub fn find_header(rows: &[Vec<String>], keys: &[&str]) -> Option<(usize, HashMap<String, usize>)> {
    for (i, row) in rows.iter().take(12).enumerate() {
        let mut cols = HashMap::new();
        for (j, cell) in row.iter().enumerate() {
            let name = cell.trim();
            if !name.is_empty() && !cols.contains_key(name) {
                cols.insert(name.to_string(), j);
            }
        }
        if keys.iter().all(|k| cols.contains_key(*k)) {
            return Some((i, cols));
        }
    }
    None
}

pub fn cell<'a>(cols: &HashMap<String, usize>, row: &'a [String], key: &str) -> &'a str {
    cols.get(key)
        .and_then(|idx| row.get(*idx))
        .map(|s| s.trim())
        .unwrap_or("")
}

pub fn norm_money(value: &str) -> f64 {
    value
        .trim()
        .replace(',', "")
        .replace('¥', "")
        .replace('￥', "")
        .parse::<f64>()
        .unwrap_or(0.0)
}

pub fn norm_date(value: &str) -> String {
    let raw = value.trim();
    if raw.is_empty() {
        return String::new();
    }
    let cleaned = raw
        .replace('年', "-")
        .replace('月', "-")
        .replace('日', "");
    let parts: Vec<&str> = cleaned
        .split(|c| c == '/' || c == '.' || c == '-')
        .filter(|s| !s.is_empty())
        .collect();
    if parts.len() >= 3 {
        if let (Ok(y), Ok(m), Ok(d)) = (
            parts[0].parse::<i64>(),
            parts[1].parse::<i64>(),
            parts[2].parse::<i64>(),
        ) {
            return format!("{:04}-{:02}-{:02}", y, m, d);
        }
    }
    raw.to_string()
}
