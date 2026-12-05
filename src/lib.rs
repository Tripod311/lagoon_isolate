mod kv;
mod ship;

use std::{cell::{Cell}, rc::Rc};

use rquickjs::{Context, Runtime, Value, Function};
use wasm_bindgen::prelude::*;
use js_sys::Function as HostFunction;

use kv::KV;
use ship::Ship;

#[unsafe(no_mangle)]
pub extern "C" fn __rquickjs_host_now_us() -> f64 {
    js_sys::Date::now() * 1000.0
}

#[wasm_bindgen]
pub struct Lagoon {
    ticks: Rc<Cell<usize>>,
    context: Context,
    _runtime: Runtime,
}

#[wasm_bindgen]
impl Lagoon {
    #[wasm_bindgen(constructor)]
    pub fn new(
        max_stack_kb: usize,
        memory_limit_kb: usize,
        max_ticks: usize,
        kv_snapshot: &str,
        host_ship: HostFunction,
        host_on_done: HostFunction,
        host_on_err: HostFunction
    ) -> Result<Lagoon, JsValue> {
        console_error_panic_hook::set_once();

        let runtime = Runtime::new()
            .map_err(|e| JsValue::from_str(&format!("Runtime error: {}", e)))?;
        
        let context = Context::full(&runtime)
            .map_err(|e| JsValue::from_str(&format!("Context error: {}", e)))?;


        let safe_stack_kb = max_stack_kb.clamp(64, 768);

        let stack_bytes = safe_stack_kb
            .checked_mul(1024)
            .ok_or_else(|| JsValue::from_str("Stack size overflow"))?;
        let memory_bytes = memory_limit_kb
            .checked_mul(1024)
            .ok_or_else(|| JsValue::from_str("Memory limit overflow"))?;

        let runtime = Runtime::new().map_err(|e| JsValue::from_str(&e.to_string()))?;
        runtime.set_max_stack_size(stack_bytes);
        runtime.set_memory_limit(memory_bytes);

        let ticks = Rc::new(Cell::new(0));
        if max_ticks > 0 {
            let ticks_clone = Rc::clone(&ticks);
            runtime.set_interrupt_handler(Some(Box::new(move || {
                let current = ticks_clone.get();
                ticks_clone.set(current + 1);
                current >= max_ticks
            })));
        }

        context
            .with(|ctx| -> rquickjs::Result<()> {
                KV::register_in_ctx(&ctx, kv_snapshot)?;
                Ship::register_in_ctx(&ctx, host_ship)?;

                // on done and on err
                let done_fn = Function::new(ctx.clone(), move |ctx| -> rquickjs::Result<()> {

                    let diff_json = KV::extract_diff_json(&ctx)?;

                    let _ = host_on_done.call1(
                        &JsValue::NULL,
                        &JsValue::from_str(&diff_json),
                    );

                    Ok(())
                })?;

                let err_fn = Function::new(ctx.clone(), move |err_msg: String| {
                    let _ = host_on_err.call1(&JsValue::NULL, &JsValue::from_str(&err_msg));
                })?;

                ctx.globals().set("__onDone", done_fn)?;
                ctx.globals().set("__onError", err_fn)?;

                Ok(())
            })
            .map_err(|e| JsValue::from_str(&e.to_string()))?;

        Ok(Lagoon {
            ticks,
            context,
            _runtime: runtime,
        })
    }

    #[wasm_bindgen]
    pub fn eval(&self, code: &str) -> Result<(), JsValue> {
        self.context.with(|ctx| {
            let res: rquickjs::Result<Value> = ctx.eval(code);

            match res {
                Ok(_) => { /* do nothing */ },
                Err(_) => {
                    let exc = ctx.catch();
                    let err_text = exc
                        .as_exception()
                        .map(|e| format!("{}\n{}", e.message().unwrap_or_default(), e.stack().unwrap_or_default()))
                        .unwrap_or_else(|| format!("{:?}", exc));
                    return Err(JsValue::from_str(&err_text));
                }
            };

            ctx.drain_jobs()
                .map_err(|e| JsValue::from_str(&format!("Job error: {:?}", e)))?;

            Ok(())
        })
    }

    #[wasm_bindgen]
    pub fn resolve(&self, req_id: u32, result_json: &str) -> Result<(), JsValue> {
        self.ticks.set(0);
        self.context.with(|ctx| {
            Ship::resolve_req(&ctx, req_id, result_json)
                .map_err(|e| JsValue::from_str(&format!("Ship resolve error: {:?}", e)))?;

            ctx.drain_jobs()
                .map_err(|e| JsValue::from_str(&format!("Job error: {:?}", e)))
        })
    }

    #[wasm_bindgen]
    pub fn reject(&self, req_id: u32, error_msg: &str) -> Result<(), JsValue> {
        self.ticks.set(0);
        self.context.with(|ctx| {
            Ship::reject_req(&ctx, req_id, error_msg)
                .map_err(|e| JsValue::from_str(&format!("Ship reject error: {:?}", e)))?;

            ctx.drain_jobs()
                .map_err(|e| JsValue::from_str(&format!("Job error: {:?}", e)))
        })
    }
}
