.PHONY: build test demo web

build:
	cargo build --locked --release --target wasm32v1-none

# Market tests deploy the compiled position contract, so build first.
test: build
	cargo test --locked

# Print a repo from start to finish: one bought back, one defaulted, one liquidated.
demo: build
	cargo test --locked -q -p repo-market demo -- --nocapture --test-threads=1

# Serve the web page at http://localhost:8080, using the live testnet addresses.
web:
	cp testnet/addresses.json web/addresses.json
	python3 -m http.server 8080 --bind 127.0.0.1 --directory web
