//! 一个平台的模型列表。来源有三个，合并去重：平台返回的、粘贴内容里写的、用户手动加的。

use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

use super::platforms::{self, NewPlatform, Platform};
use super::{now_ms, together};
use crate::error::{msg, AppResult};

/// 不是平台返回、而是用户给的模型。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Own {
    pub name: String,
    /// 手动加的可以删；不是手动的，就是粘贴内容里写的
    pub manual: bool,
    pub untested: bool,
}

/// 默认模型平台上没有：删掉了 gone，换成了 now（空的表示没有能换的）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Note {
    pub gone: String,
    pub now: String,
}

/// 界面上的一行。
#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelView {
    pub name: String,
    /// 能不能删
    pub manual: bool,
    pub untested: bool,
}

fn same(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}

impl Platform {
    fn lists(&self, name: &str) -> bool {
        self.listed.iter().any(|m| same(m, name))
    }

    /// 在列表里的写法；没有就是 None。
    pub fn find_model(&self, name: &str) -> Option<String> {
        self.all_models().into_iter().find(|m| same(m, name)).map(str::to_string)
    }

    pub fn untested(&self, name: &str) -> bool {
        !self.lists(name) && self.own.iter().any(|o| o.untested && same(&o.name, name))
    }

    pub fn model_views(&self) -> Vec<ModelView> {
        let mut out: Vec<ModelView> = vec![];
        for name in self.listed.iter().chain(self.own.iter().map(|o| &o.name)) {
            if name.trim().is_empty() || out.iter().any(|v| same(&v.name, name)) {
                continue;
            }
            // 平台自己列出来的，删了下次还会回来，也不用再测
            let manual = !self.lists(name) && self.own.iter().any(|o| o.manual && same(&o.name, name));
            out.push(ModelView { name: name.trim().into(), manual, untested: self.untested(name) });
        }
        out
    }

    fn add_own(&mut self, name: &str, manual: bool, untested: bool) {
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        match self.own.iter_mut().find(|o| same(&o.name, name)) {
            Some(o) => {
                o.manual |= manual;
                o.untested &= untested;
            }
            None => self.own.push(Own { name: name.into(), manual, untested }),
        }
    }

    /// 默认模型一定要在列表里。
    pub fn keep_default(&mut self) {
        if !self.model.is_empty() && self.find_own_or_listed(&self.model).is_none() {
            let m = self.model.clone();
            self.add_own(&m, true, false);
        }
    }

    fn find_own_or_listed(&self, name: &str) -> Option<()> {
        (self.lists(name) || self.own.iter().any(|o| same(&o.name, name))).then_some(())
    }

    /// 旧版本把平台返回的和粘贴的混在一起存，分不清，都当成粘贴的留着。
    fn sort_out_old(&mut self) {
        if self.models_at == 0 {
            for m in std::mem::take(&mut self.listed) {
                self.add_own(&m, false, false);
            }
        }
    }

    fn drop_model(&mut self, name: &str) {
        self.listed.retain(|m| !same(m, name));
        self.own.retain(|o| !same(&o.name, name));
    }
}

/// 改一个平台的模型数据。
fn change<T>(c: &Connection, id: i64, f: impl FnOnce(&mut Platform) -> AppResult<T>) -> AppResult<T> {
    together(c, || {
        let mut p = platforms::get(c, id)?;
        let out = f(&mut p)?;
        p.keep_default();
        c.execute(
            "UPDATE platforms SET model=?2, models=?3, own_models=?4, models_at=?5, model_ok=?6, model_note=?7, last_error=?8 WHERE id=?1",
            params![
                id,
                p.model,
                serde_json::to_string(&p.listed).unwrap_or_default(),
                serde_json::to_string(&p.own).unwrap_or_default(),
                p.models_at,
                p.model_ok,
                p.model_note.as_ref().and_then(|n| serde_json::to_string(n).ok()).unwrap_or_default(),
                p.last_error
            ],
        )?;
        Ok(out)
    })
}

/// 添加平台时带来的模型，合进列表。已经有默认模型就不换。
pub fn take_in(c: &Connection, id: i64, new: &NewPlatform) -> AppResult<()> {
    change(c, id, |p| {
        if p.model.is_empty() {
            p.model = new.model.trim().into();
        }
        if !new.models.is_empty() {
            p.sort_out_old();
            p.listed = new.models.clone();
            p.models_at = now_ms();
        }
        for m in &new.asked {
            p.add_own(m, false, !same(m, &new.model));
        }
        Ok(())
    })
}

/// 平台返回了新列表。粘贴的和手动加的都留着。
pub fn set_listed(c: &Connection, id: i64, list: Vec<String>) -> AppResult<()> {
    change(c, id, |p| {
        p.sort_out_old();
        p.listed = list;
        p.models_at = now_ms();
        Ok(())
    })
}

/// 问过了，平台给不出列表。原来的都不动，24 小时内不再问。
pub fn nothing_listed(c: &Connection, id: i64) -> AppResult<()> {
    change(c, id, |p| {
        p.sort_out_old();
        p.models_at = now_ms();
        Ok(())
    })
}

/// 手动加一个。还没有默认模型时，测试通过的第一个就当默认。
pub fn add(c: &Connection, id: i64, name: &str, untested: bool) -> AppResult<()> {
    change(c, id, |p| {
        p.add_own(name, true, untested);
        if p.model.is_empty() && !untested {
            p.model = name.trim().into();
            p.model_ok = p.model.clone();
            p.last_error.clear();
        }
        Ok(())
    })
}

/// 用户删掉手动加的一个。
pub fn remove(c: &Connection, id: i64, name: &str) -> AppResult<()> {
    change(c, id, |p| {
        if same(&p.model, name) {
            return msg("它是默认模型，先换成别的再删");
        }
        if p.model_views().iter().any(|v| v.manual && same(&v.name, name)) {
            p.drop_model(name);
        }
        Ok(())
    })
}

/// 平台明确说没有：从用户给的里面去掉。
pub fn drop_missing(c: &Connection, id: i64, name: &str) -> AppResult<()> {
    change(c, id, |p| {
        if !same(&p.model, name) {
            p.own.retain(|o| !same(&o.name, name));
        }
        Ok(())
    })
}

/// 换默认模型。tested：刚测过能用。
pub fn set_default(c: &Connection, id: i64, name: &str, tested: bool) -> AppResult<()> {
    change(c, id, |p| {
        p.model = p.find_model(name).unwrap_or_else(|| name.trim().into());
        p.last_error.clear();
        p.model_note = None;
        if tested {
            p.model_ok = p.model.clone();
            for o in p.own.iter_mut().filter(|o| same(&o.name, name)) {
                o.untested = false;
            }
        }
        Ok(())
    })
}

/// 默认模型 bad 平台上没有：删掉，换成 good，留一条提示。用户刚好自己换过了就什么都不做。
pub fn replace_bad(c: &Connection, id: i64, bad: &str, good: &str) -> AppResult<()> {
    change(c, id, |p| {
        if p.model != bad {
            return Ok(());
        }
        p.drop_model(bad);
        p.model = good.into();
        p.model_ok = good.into();
        p.last_error.clear();
        p.model_note = (!bad.is_empty()).then(|| Note { gone: bad.into(), now: good.into() });
        for o in p.own.iter_mut().filter(|o| same(&o.name, good)) {
            o.untested = false;
        }
        Ok(())
    })
}

/// 默认模型刚刚用成功了。
pub fn default_works(c: &Connection, id: i64, model: &str) -> AppResult<()> {
    c.execute(
        "UPDATE platforms SET last_error='', model_ok=?2 WHERE id=?1 AND model=?2 AND (last_error<>'' OR model_ok<>?2)",
        params![id, model],
    )?;
    Ok(())
}

/// 用户看过提示了。
pub fn note_seen(c: &Connection, id: i64) -> AppResult<()> {
    c.execute("UPDATE platforms SET model_note='' WHERE id=?1", [id])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::test_pool;

    fn strs(l: &[&str]) -> Vec<String> {
        l.iter().map(|s| s.to_string()).collect()
    }
    fn names(c: &Connection, id: i64) -> Vec<String> {
        platforms::get(c, id).unwrap().model_views().into_iter().map(|v| v.name).collect()
    }
    fn view(c: &Connection, id: i64, name: &str) -> ModelView {
        platforms::get(c, id).unwrap().model_views().into_iter().find(|v| v.name == name).unwrap()
    }
    fn new(model: &str, models: &[&str], asked: &[&str]) -> NewPlatform {
        NewPlatform { name: "甲".into(), api_url: "https://a.com/v1".into(), model: model.into(), models: strs(models), asked: strs(asked), ..Default::default() }
    }

    #[test]
    fn three_sources_are_merged_without_duplicates() {
        let (_d, pool) = test_pool();
        let c = pool.get().unwrap();
        let id = platforms::create(&c, &new("b", &["a", "b"], &["B", "x", "y"])).unwrap();
        add(&c, id, "hand", false).unwrap();
        add(&c, id, "A", false).unwrap();
        assert_eq!(names(&c, id), ["a", "b", "x", "y", "hand"]);
        // 平台给了新列表：它自己的换新，用户给的都还在
        set_listed(&c, id, strs(&["a", "c"])).unwrap();
        assert_eq!(names(&c, id), ["a", "c", "B", "x", "y", "hand"]);
        // 平台列出来的不能删、也不算没测过；粘贴的没测过要标出来
        assert_eq!(view(&c, id, "a"), ModelView { name: "a".into(), manual: false, untested: false });
        assert!(view(&c, id, "x").untested && !view(&c, id, "x").manual);
        assert!(view(&c, id, "hand").manual);
        // 再粘贴一次同一个平台：合并，不覆盖，默认不变
        take_in(&c, id, &new("z", &[], &["z"])).unwrap();
        assert_eq!(names(&c, id).len(), 7);
        assert_eq!(platforms::get(&c, id).unwrap().model, "b");
    }

    #[test]
    fn old_default_never_gets_lost() {
        let (_d, pool) = test_pool();
        let c = pool.get().unwrap();
        // 旧版本存的样子：列表是空的，默认模型是手填的
        let id = platforms::create(&c, &new("", &[], &[])).unwrap();
        c.execute("UPDATE platforms SET model='hy4-flash' WHERE id=?1", [id]).unwrap();
        assert_eq!(names(&c, id), ["hy4-flash"]);
        add(&c, id, "m2", false).unwrap();
        set_default(&c, id, "m2", false).unwrap();
        assert_eq!(names(&c, id), ["hy4-flash", "m2"]);
        // 旧版本混在一起存的列表，平台返回新列表后也不丢
        c.execute("UPDATE platforms SET models='[\"old\"]', models_at=0 WHERE id=?1", [id]).unwrap();
        set_listed(&c, id, strs(&["n"])).unwrap();
        assert_eq!(names(&c, id), ["n", "hy4-flash", "m2", "old"]);
    }

    #[test]
    fn only_manual_and_not_default_can_be_removed() {
        let (_d, pool) = test_pool();
        let c = pool.get().unwrap();
        let id = platforms::create(&c, &new("a", &["a"], &["p"])).unwrap();
        add(&c, id, "hand", false).unwrap();
        for keep in ["p", "没有的"] {
            remove(&c, id, keep).unwrap();
        }
        assert_eq!(names(&c, id), ["a", "p", "hand"]);
        set_default(&c, id, "hand", true).unwrap();
        assert!(remove(&c, id, "hand").is_err());
        set_default(&c, id, "a", true).unwrap();
        remove(&c, id, "hand").unwrap();
        assert_eq!(names(&c, id), ["a", "p"]);
    }
}
