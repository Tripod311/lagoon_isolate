import init, { Lagoon } from './pkg/lagoon_isolate.js';

let initPromise = null;

function ensureIsolateInit() {
	if (!initPromise) {
		initPromise = (async () => {
			const wasmUrl = new URL('./pkg/lagoon_isolate_bg.wasm', import.meta.url);

			if (wasmUrl.protocol === 'file:') {
				const fsModule = 'node:fs/promises';
				const { readFile } = await import(/* @vite-ignore */ fsModule);
				const wasmBytes = await readFile(wasmUrl);
				return init({ module_or_path: wasmBytes });
			}

			return init({ module_or_path: wasmUrl });
		})();
	}
	return initPromise;
}

async function test () {
	await ensureIsolateInit();

	let kv_init = {
		test: 1,
		someshit: [1,2,3]
	};

	let script = `
		(async () => {
			KV.set("test", KV.get("test") + 1);

			const shipResponse = await Ship.send("ping", {1:2});

			KV.set("__result", shipResponse);
		})().then(
			(result) => __onDone(JSON.stringify()),
			(err) => __onError(JSON.stringify(err))
		)
	`;

	let isolate;

	const shipHandle = async (id, method, payload) => {
		debugger;
		if (method === "ping") {
    		console.log(JSON.parse(payload));
    		queueMicrotask(() => {
    			const result = JSON.stringify("ACK");
    			isolate.resolve(id, result);
    		});
    	} else {
    		queueMicrotask(() => {
    			const result = JSON.stringify("NACK");
    			isolate.reject(id, result);
    		});
    	}
	}

	isolate = new Lagoon(
		256,
        8192,
        10000,
        JSON.stringify(kv_init),
        shipHandle,
        (res) => {
        	console.log("done recv");
        	console.log(res);
        	queueMicrotask(() => {
        		isolate.free();
        	});
        },
        (err) => {
        	console.log("err recv");
        	console.log(err);
        	queueMicrotask(() => {
        		isolate.free();
        	});
        }
	);

	isolate.eval(script);
}

test();