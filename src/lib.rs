mod kv;
mod ship;

use std::{cell::{RefCell, Cell}, rc::Rc};
use js_sys::Function as HostFunction;
use rquickjs::{Ctx, Context, Object, Function, Runtime, Value};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsValue as WasmJsValue;

use kv::KV;
use ship::Ship;

#[unsafe(no_mangle)]
pub extern "C" fn __rquickjs_host_now_us() -> f64 {
    js_sys::Date::now() * 1000.0
}

#[wasm_bindgen]
pub struct Lagoon {
    ship: Rc<RefCell<Ship>>,
    kv: Rc<RefCell<KV>>,
    context: Context,
    ticks: Rc<Cell<usize>>,
    _runtime: Runtime
}

#[wasm_bindgen]
impl Lagoon {
    #[wasm_bindgen(constructor)]
    pub fn new(
        max_stack_kb: usize,
        memory_limit_kb: usize,
        max_ticks: usize,
        kv_snapshot: &str,
        payload: &str,
        ship_fn: HostFunction
    ) -> Result<Lagoon, JsValue> {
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

        let context = Context::full(&runtime).map_err(|e| JsValue::from_str(&e.to_string()))?;

        // setup KV and Ship

        let ship = Rc::new(RefCell::new(Ship::new(ship_fn)));

        fn qjs_rpc_call<'js>(
            ship: &Rc<RefCell<Ship>>,
            ctx: Ctx<'js>,
            method: String,
            payload: Value<'js>,
        ) -> rquickjs::Result<Value<'js>> {
            ship.borrow_mut().send_request(&ctx, method, payload)
        }

        fn qjs_get<'js>(
            kv: &Rc<RefCell<KV>>,
            ctx: Ctx<'js>,
            key: String,
        ) -> rquickjs::Result<Value<'js>> {
            kv.borrow().get(&ctx, key)
        }

        fn qjs_set<'js>(
            kv: &Rc<RefCell<KV>>,
            ctx: Ctx<'js>,
            key: String,
            val: Value<'js>,
        ) -> rquickjs::Result<()> {
            kv.borrow_mut().set(&ctx, key, val)
        }

        let kv =context
            .with(|ctx| -> rquickjs::Result<Rc<RefCell<KV>>> {
                let kv_instance = Rc::new(RefCell::new(KV::new(
                    &ctx,
                    kv_snapshot
                )?));

                let kv_obj = Object::new(ctx.clone())?;

                let kv_for_get = Rc::clone(&kv_instance);
                let get_fn = Function::new(ctx.clone(), move |ctx, key| {
                    qjs_get(&kv_for_get, ctx, key)
                })?;

                let kv_for_set = Rc::clone(&kv_instance);
                let set_fn = Function::new(ctx.clone(), move |ctx, key, val| {
                    qjs_set(&kv_for_set, ctx, key, val)
                })?;


                kv_obj.set("get", get_fn)?;
                kv_obj.set("set", set_fn)?;

                ctx.globals().set("KV", kv_obj)?;

                let ship_clone = Rc::clone(&ship);
                let ship_fn = Function::new(ctx.clone(), move |ctx,method,payload| {
                    qjs_rpc_call(&ship_clone, ctx, method, payload)
                })?;

                ctx.globals().set("Ship", ship_fn)?;

                // set payload args as global Args

                let parsed_args = ctx.json_parse(payload)?;

                ctx.globals().set("Args", parsed_args)?;

                Ok(kv_instance)
            })
            .map_err(|e| JsValue::from_str(&e.to_string()))?;

        Ok(Lagoon {
            _runtime: runtime,
            context,
            kv,
            ship,
            ticks
        })
    }

    #[wasm_bindgen]
    pub fn eval(&self, code: &str) -> Result<String, JsValue> {
        self.ticks.set(0);
        self.context.with(|ctx| {
            let result: Value = ctx
                .eval(code)
                .map_err(|e| JsValue::from_str(&format!("{:?}", e)))?;

            let out = result
                .as_string()
                .and_then(|s| s.to_string().ok())
                .unwrap_or_else(|| format!("{:?}", result));

            Ok(out)
        })
    }

    #[wasm_bindgen]
    pub fn take_diff_json(&self) -> Result<String, WasmJsValue> {
        self.context.with(|ctx| {
            let diff_val = self
                .kv
                .borrow()
                .get_diff(&ctx)
                .map_err(|e| WasmJsValue::from_str(&format!("{:?}", e)))?;

            let json = ctx
                .json_stringify(diff_val)
                .map_err(|e| WasmJsValue::from_str(&e.to_string()))?
                .and_then(|s| s.to_string().ok())
                .unwrap_or_else(|| "{}".to_string());

            Ok(json)
        })
    }

    #[wasm_bindgen]
    pub fn resolve(&self, req_id: u32, result_json: &str) -> Result<(), JsValue> {
        self.ticks.set(0);
        let req = self.ship.borrow_mut().pending.remove(&req_id);

        if let Some(req) = req {
            self.context.with(|ctx| -> rquickjs::Result<()> {
                let resolve_fn = req.resolve.restore(&ctx)?;
                let val = ctx.json_parse(result_json)?;
                resolve_fn.call::<_, ()>((val,))?;
                Ok(())
            })
            .map_err(|e| JsValue::from_str(&format!("{:?}", e)))?;

            // Обязательно прокручиваем очередь микротасков, чтобы код после `await` выполнился!
            self.drain_jobs()?;
        }

        Ok(())
    }

    #[wasm_bindgen]
    pub fn reject(&self, req_id: u32, error_msg: &str) -> Result<(), JsValue> {
        self.ticks.set(0);
        let req = self.ship.borrow_mut().pending.remove(&req_id);

        if let Some(req) = req {
            self.context.with(|ctx| -> rquickjs::Result<()> {
                let reject_fn = req.reject.restore(&ctx)?;
                reject_fn.call::<_, ()>((error_msg,))?;
                Ok(())
            })
            .map_err(|e| JsValue::from_str(&format!("{:?}", e)))?;

            self.drain_jobs()?;
        }

        Ok(())
    }
}

impl Lagoon {
    fn drain_jobs(&self) -> Result<(), JsValue> {
        self.context.with(|ctx| {
            ctx.drain_jobs()
                .map_err(|e| JsValue::from_str(&format!("Job error: {:?}", e)))
        })
    }
}