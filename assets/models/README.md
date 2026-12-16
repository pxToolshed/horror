# models

glTF models exported from upstruct. `assets/levels/*.placements.ron` decides where they stand.
In dev builds, models that are not placed yet are lined up in a preview row.

With `cargo run --features dev` hot reload is on: when a file here is overwritten (e.g. a new
export from upstruct), the model and its collision update in the running app.
