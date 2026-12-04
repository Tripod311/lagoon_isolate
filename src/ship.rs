use std::collections::HashMap;

use js_sys::Function as HostFunction;
use rquickjs::{Ctx, Function, Persistent, Value as QjsValue};
use wasm_bindgen::JsValue;

pub struct PendingRequest {
    pub resolve: Persistent<Function<'static>>,
    pub reject: Persistent<Function<'static>>,
}

pub struct Ship {
    pub next_id: u32,
    pub pending: HashMap<u32, PendingRequest>,
    pub host_send: HostFunction
}

impl Ship {
    pub fn new(host_send: HostFunction) -> Self {
        Self {
            next_id: 1,
            pending: HashMap::new(),
            host_send,
        }
    }

    pub fn send_request<'js>(
        &mut self,
        ctx: &Ctx<'js>,
        method: String,
        payload: QjsValue<'js>,
    ) -> rquickjs::Result<QjsValue<'js>> {
        let id = self.next_id;
        self.next_id += 1;

        let (promise, resolve, reject) = ctx.promise()?;

        self.pending.insert(
            id,
            PendingRequest {
                resolve: Persistent::save(ctx, resolve),
                reject: Persistent::save(ctx, reject),
            },
        );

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