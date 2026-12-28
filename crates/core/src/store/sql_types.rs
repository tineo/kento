//! Cómo se guarda y se lee cada tipo del dominio.

use rusqlite::{
    ToSql,
    types::{FromSql, FromSqlError, FromSqlResult, ToSqlOutput, ValueRef},
};

use crate::domain::{
    ArxivId, CollectionId, Doi, FileId, Handle, Isbn, Issn, ItemId, ItemType, LibraryPath,
    ReviewStatus, Role, Sha256, Source, SyncStatus, TagId,
};

macro_rules! stored_as_integer {
    ($($id:ident),+) => {$(
        impl ToSql for $id {
            fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
                self.0.to_sql()
            }
        }

        impl FromSql for $id {
            fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
                i64::column_result(value).map(Self)
            }
        }
    )+};
}

macro_rules! stored_as_text {
    ($($name:ident),+; $read:expr) => {$(
        impl ToSql for $name {
            fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
                Ok(self.as_str().into())
            }
        }

        impl FromSql for $name {
            fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
                let read: fn(&str) -> FromSqlResult<Self> = $read;
                read(value.as_str()?)
            }
        }
    )+};
}

stored_as_integer!(ItemId, FileId, CollectionId, TagId);
stored_as_text!(Doi, ArxivId, Handle, Isbn, Issn, LibraryPath; |text| {
    Ok(Self::from_checked(text.to_owned()))
});
stored_as_text!(ItemType, ReviewStatus, Role, Source, SyncStatus; |text| {
    Self::parse(text).ok_or_else(|| FromSqlError::other(UnknownValue(text.to_owned())))
});

/// Los CHECK lo impiden, así que solo puede salir de una base alterada a mano.
#[derive(Debug, thiserror::Error)]
#[error("valor desconocido: «{0}»")]
struct UnknownValue(String);

impl ToSql for Sha256 {
    fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
        Ok(self.to_string().into())
    }
}

impl FromSql for Sha256 {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        Self::parse(value.as_str()?).map_err(FromSqlError::other)
    }
}
