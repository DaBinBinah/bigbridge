//! 统一错误。文字会直接显示给用户，所以都是简单中文；不能带完整 Key。

use serde::Serialize;

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("{0}")]
    Msg(String),
    #[error("数据库出错：{0}")]
    Db(#[from] rusqlite::Error),
    #[error("数据库连接失败：{0}")]
    Pool(#[from] r2d2::Error),
    #[error("文件读写失败：{0}")]
    Io(#[from] std::io::Error),
}

pub type AppResult<T> = Result<T, AppError>;

pub fn msg<T>(text: impl Into<String>) -> AppResult<T> {
    Err(AppError::Msg(text.into()))
}

impl Serialize for AppError {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_string())
    }
}
