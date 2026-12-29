//! 模型列表：拉取、手动加、换默认，以及默认模型存错时自动换掉。

use super::more::{html, models};
use super::*;
use crate::proxy::models::{add, check_default, refresh, set_default};
use crate::store::platforms::Platform;
use crate::store::set_clock_offset;

const A: &str = "sk-model-aaaaaaa1";
const CHAT: &str = "/v1/chat/completions";
const LIST: &str = "/v1/models";
const DAY: i64 = 24 * 3600 * 1000;

fn no_model() -> Reply {
    err(404, json!({"error":{"message":"The model `333` does not exist","code":"model_not_found"}}))
}
fn names(l: &[&str]) -> Vec<String> {
    l.iter().map(|s| s.to_string()).collect()
}

impl Bed {
    fn get(&self, id: i64) -> Platform {
        platforms::get(&self.pool.get().unwrap(), id).unwrap()
    }
    fn list(&self, id: i64) -> Vec<String> {
        self.get(id).model_views().into_iter().map(|v| v.name).collect()
    }
    /// 手动加几个，返回每个的结果。
    async fn add(&self, id: i64, l: &[&str]) -> Vec<&'static str> {
        add(&self.state, id, names(l)).await.unwrap().into_iter().map(|a| a.result).collect()
    }
}

/// 发给平台的模型名，按先后。
fn asked(f: &Fake) -> Vec<String> {
    f.seen().iter().filter(|s| s.path == CHAT).map(|s| s.body["model"].as_str().unwrap().to_string()).collect()
}
fn list_calls(f: &Fake) -> usize {
    f.seen().iter().filter(|s| s.path == LIST).count()
}

#[tokio::test]
async fn full_list_is_saved_and_refreshed_after_a_day() {
    let f = Fake::start().await;
    f.script(LIST, vec![models(&["qwen-plus", "qwen-turbo", "qwen-max"])]);
    let bed = Bed::new().await;
    let id = bed.platform("甲", &f, "qwen-plus", &[A]);
    assert_eq!(refresh(&bed.state, id, false).await.unwrap(), None);
    assert_eq!(bed.list(id), ["qwen-max", "qwen-plus", "qwen-turbo"], "三个都存下来");
    // 24 小时内再打开不拉，点“重新获取”就拉
    refresh(&bed.state, id, false).await.unwrap();
    assert_eq!(list_calls(&f), 1);
    refresh(&bed.state, id, true).await.unwrap();
    assert_eq!(list_calls(&f), 2);
    set_clock_offset(DAY + 1000);
    refresh(&bed.state, id, false).await.unwrap();
    assert_eq!(list_calls(&f), 3);
}

#[tokio::test]
async fn failed_or_empty_list_changes_nothing() {
    for (reply, why) in [(html(404), "model_missing"), (models(&[]), "empty"), (Reply::Hang, "timeout"), (err(500, json!({})), "server_error")] {
        let f = Fake::start().await;
        f.script(LIST, vec![models(&["a1", "b1", "c1"]), reply]);
        let bed = Bed::new().await;
        let id = bed.platform("甲", &f, "b1", &[A]);
        refresh(&bed.state, id, true).await.unwrap();
        bed.add(id, &["hand"]).await;
        bed.state.set_header_timeout(Duration::from_millis(200));
        let before = bed.list(id);
        assert_eq!(before, ["a1", "b1", "c1", "hand"]);
        assert_eq!(refresh(&bed.state, id, true).await.unwrap(), Some(why));
        assert_eq!((bed.list(id), bed.get(id).model), (before, "b1".to_string()), "{why}");
        assert_eq!(bed.key(A).status, "unknown", "拉列表失败不怪 Key");
        // 给不出来的 24 小时内不再问；超时这类下次打开再试
        let n = list_calls(&f);
        set_clock_offset(DAY + 1000);
        refresh(&bed.state, id, false).await.unwrap();
        refresh(&bed.state, id, false).await.unwrap();
        let again = list_calls(&f) - n;
        assert_eq!(again, if matches!(why, "timeout" | "server_error") { 2 } else { 1 }, "{why}");
        set_clock_offset(0);
    }
}

#[tokio::test]
async fn several_names_can_be_added_at_once() {
    let f = Fake::start().await;
    let bed = Bed::new().await;
    let id = bed.platform("甲", &f, "m", &[A]);
    assert_eq!(bed.add(id, &["a1", "b1", "c1"]).await, ["ok", "ok", "ok"]);
    assert_eq!(bed.list(id), ["m", "a1", "b1", "c1"]);
    assert_eq!(asked(&f), ["a1", "b1", "c1"], "每个都测过");
    assert!(bed.get(id).model_views().iter().all(|v| v.manual && !v.untested));
    // 已经有的不再测、不重复
    assert_eq!(bed.add(id, &["A1"]).await, ["known"]);
    assert_eq!((bed.list(id).len(), asked(&f).len()), (4, 3));
    assert!(bed.records().is_empty(), "测试不算进记录");
}

#[tokio::test]
async fn unknown_model_is_refused() {
    let f = Fake::start().await;
    f.script(CHAT, vec![no_model()]);
    let bed = Bed::new().await;
    let id = bed.platform("甲", &f, "m", &[A]);
    assert_eq!(bed.add(id, &["333"]).await, ["missing"]);
    assert_eq!((bed.list(id), bed.get(id).model), (names(&["m"]), "m".to_string()));
    assert_eq!(bed.key(A).status, "unknown", "不怪 Key");
    assert!(set_default(&bed.state, id, "333").await.is_err(), "不在列表里的不能设为默认");
}

#[tokio::test]
async fn unsure_model_is_marked_and_not_made_default() {
    let f = Fake::start().await;
    f.script(CHAT, vec![err(429, rate_limited())]);
    let bed = Bed::new().await;
    // 连默认模型都没有时，测不准的也不能当默认
    let id = bed.platform("甲", &f, "", &[A]);
    assert_eq!(bed.add(id, &["x1", "x2"]).await, ["unsure", "unsure"]);
    assert_eq!(asked(&f), ["x1"], "正在限流，后面的不用再发");
    assert!(bed.get(id).model_views().iter().all(|v| v.untested));
    assert_eq!(bed.get(id).model, "");
    // 点它：先测，测不准就不换
    assert_eq!(set_default(&bed.state, id, "x1").await.unwrap(), "unsure");
    assert_eq!(bed.get(id).model, "");
    // 能用了就换上，标记也去掉
    f.script(CHAT, vec![ok("好")]);
    assert_eq!(set_default(&bed.state, id, "x1").await.unwrap(), "ok");
    assert_eq!((bed.get(id).model.as_str(), bed.get(id).untested("x1"), bed.get(id).untested("x2")), ("x1", false, true));
    // 平台说没有：去掉，默认不变
    f.script(CHAT, vec![no_model()]);
    assert_eq!(set_default(&bed.state, id, "x2").await.unwrap(), "missing");
    assert_eq!((bed.list(id), bed.get(id).model.as_str()), (names(&["x1"]), "x1"));
}

#[tokio::test]
async fn a_key_is_never_sent_as_a_model_name() {
    let f = Fake::start().await;
    let bed = Bed::new().await;
    let id = bed.platform("甲", &f, "m", &[A]);
    for bad in [A, "sk-abcdefghijklmnop1234"] {
        assert!(add(&bed.state, id, names(&["a1", bad])).await.is_err());
    }
    assert!(f.seen().is_empty() && bed.list(id) == ["m"]);
}

#[tokio::test]
async fn auto_uses_the_new_default_undo_works_and_it_survives_restart() {
    let f = Fake::start().await;
    f.script(LIST, vec![models(&["a1", "b1", "c1"])]);
    let bed = Bed::new().await;
    let id = bed.platform("甲", &f, "a1", &[A]);
    refresh(&bed.state, id, false).await.unwrap();
    let last = |f: &Fake| asked(f).pop().unwrap();
    bed.chat("auto").await;
    assert_eq!(last(&f), "a1");
    assert_eq!(set_default(&bed.state, id, "b1").await.unwrap(), "ok");
    bed.chat("auto").await;
    assert_eq!(last(&f), "b1", "下一次请求就用新的");
    set_default(&bed.state, id, "a1").await.unwrap();
    bed.chat("auto").await;
    assert_eq!(last(&f), "a1", "撤销能换回来");
    set_default(&bed.state, id, "c1").await.unwrap();
    let bed = bed.restart().await;
    assert_eq!((bed.get(id).model.as_str(), bed.list(id).len()), ("c1", 3));
    bed.chat("auto").await;
    assert_eq!(last(&f), "c1", "重启后还在");
}

/// 默认模型存成了 333，原来能用的那个没进列表，只在请求记录里还有。
#[tokio::test]
async fn wrong_default_is_replaced_once_with_one_that_works() {
    let f = Fake::start().await;
    let bed = Bed::new().await;
    let id = bed.platform("小程序", &f, "hy4-flash", &[A]);
    bed.chat("auto").await;
    // 旧版本留下的样子
    let sql = "UPDATE platforms SET model='333', models='[]', own_models='[]', model_ok='', models_at=0";
    bed.pool.get().unwrap().execute(sql, []).unwrap();
    f.script(CHAT, vec![no_model(), ok("好")]);
    check_default(&bed.state, id).await.unwrap();
    let p = bed.get(id);
    assert_eq!((p.model.as_str(), bed.list(id)), ("hy4-flash", names(&["hy4-flash"])));
    let n = p.model_note.unwrap();
    assert_eq!((n.gone.as_str(), n.now.as_str()), ("333", "hy4-flash"));
    // 看过提示就没了；确认能用以后不再测
    model_list::note_seen(&bed.pool.get().unwrap(), id).unwrap();
    let sent = f.seen().len();
    let bed = bed.restart().await;
    check_default(&bed.state, id).await.unwrap();
    assert_eq!((f.seen().len(), bed.get(id).model_note.is_none()), (sent, true));
}

#[tokio::test]
async fn wrong_default_without_any_replacement_asks_the_user() {
    let f = Fake::start().await;
    f.script(CHAT, vec![no_model()]);
    let bed = Bed::new().await;
    let id = bed.platform("甲", &f, "333", &[A]);
    check_default(&bed.state, id).await.unwrap();
    let p = bed.get(id);
    assert_eq!((p.model.as_str(), bed.list(id).len()), ("", 0));
    assert_eq!(p.model_note.unwrap().now, "");
    // 手动加的第一个能用的就当默认
    f.script(CHAT, vec![ok("好")]);
    assert_eq!(bed.add(id, &["good"]).await, ["ok"]);
    assert_eq!(bed.get(id).model, "good");
}

#[tokio::test]
async fn default_is_kept_when_the_answer_is_not_clear() {
    for reply in [err(429, rate_limited()), html(404), err(500, json!({})), err(401, json!({"error":{"message":"invalid api key"}}))] {
        let f = Fake::start().await;
        f.script(CHAT, vec![reply]);
        let bed = Bed::new().await;
        let id = bed.platform("甲", &f, "m1", &[A]);
        check_default(&bed.state, id).await.unwrap();
        let p = bed.get(id);
        assert_eq!((p.model.as_str(), p.model_note), ("m1", None));
        assert_eq!(bed.key(A).status, "unknown", "自动检查不改 Key 的状态");
    }
    // 默认的确定没有，但别的暂时测不准：先不动，等下次
    let f = Fake::start().await;
    f.script(CHAT, vec![no_model(), err(429, rate_limited())]);
    let bed = Bed::new().await;
    let id = bed.platform("甲", &f, "333", &[A]);
    model_list::set_listed(&bed.pool.get().unwrap(), id, names(&["a1", "b1"])).unwrap();
    check_default(&bed.state, id).await.unwrap();
    let p = bed.get(id);
    assert_eq!((p.model.as_str(), p.last_error.as_str(), p.model_note), ("333", "model_missing", None));
}

/// 粘贴内容里写了几个模型：第一个平台说没有，就接着试下一个，并告诉界面别存它。
#[tokio::test]
async fn pasted_models_are_tried_in_turn() {
    use crate::proxy::probe::{probe, Input};
    let f = Fake::start().await;
    f.script(LIST, vec![html(404)]).script(CHAT, vec![no_model(), ok("好")]);
    let bed = Bed::new().await;
    let i = Input { api_url: f.url.clone(), key: A.into(), format: "openai".into(), models: names(&["333", "b1", "c1"]) };
    let r = probe(&bed.state, i).await.unwrap();
    assert!(r.ok, "{r:?}");
    assert_eq!((r.model.as_str(), r.missing), ("b1", names(&["333"])));
}
