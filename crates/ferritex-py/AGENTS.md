# Python native bridge

Keep Rust work detached from the GIL and map ordinary failures and caught
panics to structured Python errors. Keep native signatures and `.pyi` files
in sync. Rebuild using `maturin develop --release` at the root before testing.
