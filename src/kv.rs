use std::collections::HashMap;

use rquickjs::{Ctx, Object, Persistent, Value as JsValue};

pub struct KV {
    snapshot: Persistent<Object<'static>>,
    diff: HashMap<String, Persistent<JsValue<'static>>>,
}

impl KV {
    pub fn new<'js>(
        ctx: &Ctx<'js>,
        snapshot_json: &str,
    ) -> rquickjs::Result<Self> {
        let parsed_val = ctx.json_parse(snapshot_json)?;
        let snapshot_obj = parsed_val
            .into_object()
            .unwrap_or_else(|| Object::new(ctx.clone()).unwrap());

        Ok(Self {
            snapshot: Persistent::save(ctx, snapshot_obj),
            diff: HashMap::new(),
        })
    }

    pub fn get<'js>(&self, ctx: &Ctx<'js>, key: String) -> rquickjs::Result<JsValue<'js>> {
        if let Some(persistent_val) = self.diff.get(&key) {
            return persistent_val.clone().restore(ctx);
        }

        let snap_obj = self.snapshot.clone().restore(ctx)?;
        if snap_obj.contains_key(&key)? {
            return snap_obj.get(&key);
        }

        return Ok(JsValue::new_undefined(ctx.clone()));
    }

    pub fn set<'js>(&mut self, ctx: &Ctx<'js>, key: String, value: JsValue<'js>) -> rquickjs::Result<()> {
        let persistent_val = Persistent::save(ctx, value.clone());
        self.diff.insert(key.clone(), persistent_val);

        Ok(())
    }

    pub fn get_diff<'js>(&self, ctx: &Ctx<'js>) -> rquickjs::Result<JsValue<'js>> {
        let diff_obj = Object::new(ctx.clone())?;

        for (key, persistent_val) in &self.diff {
            let val = persistent_val.clone().restore(ctx)?;
            diff_obj.set(key, val)?;
        }

        Ok(diff_obj.into_value())
    }
}
