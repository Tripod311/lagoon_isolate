use rquickjs::{
    class::Trace,
    Class, Ctx, Object, Result, Value, JsLifetime};

#[derive(Trace, JsLifetime)]
#[rquickjs::class]
pub struct KV<'js> {
    snapshot: Object<'js>,
    diff: Object<'js>,
}

#[rquickjs::methods]
impl<'js> KV<'js> {
    pub fn get(&self, ctx: Ctx<'js>, key: String) -> Result<Value<'js>> {
        if self.diff.contains_key(&key)? {
            return self.diff.get(&key);
        }

        if self.snapshot.contains_key(&key)? {
            return self.snapshot.get(&key);
        }

        Ok(Value::new_undefined(ctx))
    }

    pub fn set(&mut self, key: String, val: Value<'js>) -> Result<()> {
        self.diff.set(&key, val)?;
        Ok(())
    }
}

impl<'js> KV<'js> {
    pub fn register_in_ctx(ctx: &Ctx<'js>, snapshot_json: &str) -> Result<()> {
        let parsed = ctx.json_parse(snapshot_json)?;
        
        let snapshot = parsed
            .into_object()
            .unwrap_or_else(|| Object::new(ctx.clone()).unwrap());

        let diff = Object::new(ctx.clone())?;

        let kv_instance = Class::instance(ctx.clone(), KV { snapshot, diff })?;
        ctx.globals().set("KV", kv_instance)?;

        Ok(())
    }

    pub fn extract_diff_json(ctx: &Ctx<'js>) -> Result<String> {
        let kv_class: Class<'js, KV<'js>> = ctx.globals().get("KV")?;
        let kv_ref = kv_class.borrow();

        let json = ctx
            .json_stringify(kv_ref.diff.clone())?
            .and_then(|s| s.to_string().ok())
            .unwrap_or_else(|| "{}".to_string());

        Ok(json)
    }
}

