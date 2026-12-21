use crate::db::error::{DbError, DbResult};
use crate::db::query::CellValue;
use postgres::Row;
use postgres::types::{FromSql, IsNull, ToSql, Type, to_sql_checked};
use std::error::Error as StdError;

#[derive(Debug)]
pub(in crate::db::postgres) struct PgBindParam<'a>(pub &'a CellValue);

impl ToSql for PgBindParam<'_> {
    fn to_sql(
        &self,
        ty: &Type,
        out: &mut postgres::types::private::BytesMut,
    ) -> Result<IsNull, Box<dyn StdError + Sync + Send>> {
        match self.0 {
            CellValue::Null => Ok(IsNull::Yes),
            CellValue::Integer(n) => match *ty {
                Type::INT2 => (*n as i16).to_sql(ty, out),
                Type::INT4 => (*n as i32).to_sql(ty, out),
                Type::INT8 => n.to_sql(ty, out),
                Type::OID => (*n as u32).to_sql(ty, out),
                Type::FLOAT4 => (*n as f32).to_sql(ty, out),
                Type::FLOAT8 => (*n as f64).to_sql(ty, out),
                _ => n.to_string().to_sql(ty, out),
            },
            CellValue::Float(f) => match *ty {
                Type::FLOAT4 => (*f as f32).to_sql(ty, out),
                Type::FLOAT8 => f.to_sql(ty, out),
                _ => f.to_string().to_sql(ty, out),
            },
            CellValue::Text(s) => match *ty {
                Type::BOOL => match s.trim().to_ascii_lowercase().as_str() {
                    "true" | "t" | "1" => true.to_sql(ty, out),
                    "false" | "f" | "0" => false.to_sql(ty, out),
                    _ => Err(format!("Invalid boolean value: '{s}'").into()),
                },
                Type::INT2 => s.trim().parse::<i16>()?.to_sql(ty, out),
                Type::INT4 => s.trim().parse::<i32>()?.to_sql(ty, out),
                Type::INT8 => s.trim().parse::<i64>()?.to_sql(ty, out),
                Type::FLOAT4 => s.trim().parse::<f32>()?.to_sql(ty, out),
                Type::FLOAT8 => s.trim().parse::<f64>()?.to_sql(ty, out),
                _ => s.to_sql(ty, out),
            },
            CellValue::Bytes(bytes) => bytes.as_slice().to_sql(ty, out),
        }
    }

    fn accepts(_ty: &Type) -> bool {
        true
    }

    to_sql_checked!();
}

struct PgCell(CellValue);

impl<'a> FromSql<'a> for PgCell {
    fn from_sql(ty: &Type, raw: &'a [u8]) -> Result<Self, Box<dyn StdError + Sync + Send>> {
        let val = match *ty {
            Type::BOOL => {
                let b = <bool as FromSql>::from_sql(ty, raw)?;
                CellValue::Text(if b { "true" } else { "false" }.to_string())
            }
            Type::INT2 => CellValue::Integer(<i16 as FromSql>::from_sql(ty, raw)? as i64),
            Type::INT4 => CellValue::Integer(<i32 as FromSql>::from_sql(ty, raw)? as i64),
            Type::INT8 => CellValue::Integer(<i64 as FromSql>::from_sql(ty, raw)?),
            Type::OID => CellValue::Integer(<u32 as FromSql>::from_sql(ty, raw)? as i64),
            Type::FLOAT4 => CellValue::Float(<f32 as FromSql>::from_sql(ty, raw)? as f64),
            Type::FLOAT8 => CellValue::Float(<f64 as FromSql>::from_sql(ty, raw)?),
            Type::BYTEA => CellValue::Bytes(<Vec<u8> as FromSql>::from_sql(ty, raw)?),
            Type::JSONB => {
                let json = if raw.first() == Some(&1) {
                    std::str::from_utf8(&raw[1..])?
                } else {
                    std::str::from_utf8(raw)?
                };
                CellValue::Text(json.to_string())
            }
            Type::UUID if raw.len() == 16 => CellValue::Text(format_uuid_bytes(raw)),
            _ => match std::str::from_utf8(raw) {
                Ok(text) => CellValue::Text(text.to_string()),
                Err(_) => CellValue::Bytes(raw.to_vec()),
            },
        };
        Ok(PgCell(val))
    }

    fn accepts(_ty: &Type) -> bool {
        true
    }
}

fn format_uuid_bytes(b: &[u8]) -> String {
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        b[0],
        b[1],
        b[2],
        b[3],
        b[4],
        b[5],
        b[6],
        b[7],
        b[8],
        b[9],
        b[10],
        b[11],
        b[12],
        b[13],
        b[14],
        b[15]
    )
}

pub(super) fn cell_from_simple_text(raw: Option<&str>) -> CellValue {
    match raw {
        Some(text) => CellValue::Text(text.to_string()),
        None => CellValue::Null,
    }
}

pub(in crate::db::postgres) fn row_to_cells(row: &Row) -> DbResult<Vec<CellValue>> {
    let mut values = Vec::with_capacity(row.len());
    for i in 0..row.len() {
        let cell: Option<PgCell> = row
            .try_get(i)
            .map_err(|err| DbError::InvalidOperation(format!("Column decode error: {err}")))?;
        values.push(cell.map(|c| c.0).unwrap_or(CellValue::Null));
    }
    Ok(values)
}
