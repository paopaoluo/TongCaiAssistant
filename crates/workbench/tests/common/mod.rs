use serde_json::{Value, json};

pub fn project() -> (Value, Value) {
    let mut p = json!({
        "version":2,"name":"项目保密标记","no":"编号保密标记","designer":"人员保密标记",
        "db":{"grades":[{"管道等级":"SAMPLE","管子名称":"材料保密标记","管子材料":"材质保密标记","管子标准号":"标准保密标记","管子壁厚表":"无"}]},
        "lines":[
            {"id":"selected","tag":"秘密管号-A-25-SAMPLE","media":"秘密介质","grade":"SAMPLE","dn":"25","start":"设备保密标记","end":"终点保密标记","items":[
                {"id":"one","cat":"AGZ","qty":"2.5","unit":"m","note":"说明保密标记"},
                {"id":"two","cat":"AGZ","qty":"3.75","unit":"m"},
                {"id":"three","cat":"BFM","qty":"","unit":"个"},
                {"id":"four","cat":"BFM","qty":"1","unit":"个"}]},
            {"id":"another","tag":"秘密管号-B-25-SAMPLE","media":"秘密介质","grade":"SAMPLE","dn":"25","items":[
                {"id":"other","cat":"AGZ","qty":"98765","unit":"m"}]}],
        "features":{"selected":{"设计压力":"压力保密标记","备注":"备注保密标记"}},
        "manual":[{"cat":"EQT","id":"manual","lineId":"selected","name":"手工名称","spec":"手工规格","qty":"2","unit":"单位保密标记"}]
    });
    let mut r = tc_mto::build(&p).unwrap();
    let a = json!({"tag":p["lines"][0]["tag"],"name":"旧表保密标记","rows":"1 / 2 / 3"});
    let b = json!({"tag":p["lines"][1]["tag"]});
    let tag = p["lines"][0]["tag"].as_str().unwrap();
    r["archive"] = json!({"trace":{(tag):[a]},"incomp":[a,b],"ambiguous":[b],"missing":[a,b]});
    p["legacy"] = json!({"stages":{"formal":[a,b]}});
    r["fits"] = json!([
        {"lineId":"selected","state":"待核","auto":true,"bolt":null,"note":"私有意见"},
        {"lineId":"selected","state":"异常","auto":false},
        {"lineId":"another","state":"异常","auto":true}
    ]);
    (p, r)
}

pub fn summary() -> Value {
    let (p, r) = project();
    tc_workbench::from_report(&p, &r, "selected").unwrap()
}
