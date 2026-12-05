use js_sys::Function as HostFunction;
use rquickjs::{
    class::Trace,
    Class, Ctx, Function, JsLifetime, Result, Value,
};
use wasm_bindgen::JsValue;

#[derive(Trace, JsLifetime)]
pub struct PendingRequest<'js> {
    #[qjs(skip_trace)]
    pub id: u32,
    pub resolve: Function<'js>,
    pub reject: Function<'js>,
}

#[derive(Trace, JsLifetime)]
#[rquickjs::class]
pub struct Ship<'js> {
    #[qjs(skip_trace)]
    next_id: u32,
    pending: Vec<PendingRequest<'js>>,
    #[qjs(skip_trace)]
    host_send: HostFunction,
}

#[rquickjs::methods]
impl<'js> Ship<'js> {
    pub fn send(
        &mut self,
        ctx: Ctx<'js>,
        method: String,
        payload: Value<'js>,
    ) -> Result<Value<'js>> {
        let id = self.next_id;
        self.next_id += 1;

        let (promise, resolve, reject) = ctx.promise()?;

        self.pending.push(PendingRequest {
            id,
            resolve,
            reject,
        });

        let payload_json = ctx
            .json_stringify(payload)?
            .and_then(|s| s.to_string().ok())
            .unwrap_or_else(|| "null".to_string());

        let _ = self.host_send.call3(
            &JsValue::NULL,
            &JsValue::from(id),
            &JsValue::from_str(&method),
            &JsValue::from_str(&payload_json),
        );

        Ok(promise.into_value())
    }
}

impl<'js> Ship<'js> {
    pub fn register_in_ctx(ctx: &Ctx<'js>, host_send: HostFunction) -> Result<()> {
        let ship_instance = Class::instance(
            ctx.clone(),
            Ship {
                next_id: 1,
                pending: Vec::new(),
                host_send,
            },
        )?;

        ctx.globals().set("Ship", ship_instance)?;
        Ok(())
    }

    fn take_pending(&mut self, req_id: u32) -> Option<PendingRequest<'js>> {
        self.pending
            .iter()
            .position(|req| req.id == req_id)
            .map(|idx| self.pending.swap_remove(idx))
    }

    pub fn resolve_req(ctx: &Ctx<'js>, req_id: u32, result_json: &str) -> Result<()> {
        let ship_class: Class<'js, Ship<'js>> = ctx.globals().get("Ship")?;
        let req = ship_class.borrow_mut().take_pending(req_id);

        if let Some(req) = req {
            let val = ctx.json_parse(result_json)?;
            req.resolve.call::<_, ()>((val,))?;
        }

        Ok(())
    }

    pub fn reject_req(ctx: &Ctx<'js>, req_id: u32, error_msg: &str) -> Result<()> {
        let ship_class: Class<'js, Ship<'js>> = ctx.globals().get("Ship")?;
        let req = ship_class.borrow_mut().take_pending(req_id);

        if let Some(req) = req {
            req.reject.call::<_, ()>((error_msg,))?;
        }

        Ok(())
    }
}
