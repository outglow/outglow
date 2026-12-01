Writes an item of the application to the store straight through the HAL,
unlike [`nv_store`](Cx::nv_store): it does not first ask the store for room
(`Nv::nv_fits`, `Nv::nv_ready`, and so never waits for it) and does not count
as one of the stack's writes. For a small record written only on a deliberate
change by the user (a lamp's product settings written over ZCL).
