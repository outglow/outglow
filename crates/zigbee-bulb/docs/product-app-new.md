The product around `app`: `manufacturer_code` is the node's (the BLE
settings and the BLE counters of Diagnostics answer only frames with it),
`ble` whether the product has BLE (the cluster 0xFC5F is served and reset
only then), `clusters` the input clusters of endpoint 1
([`endpoint_clusters`], with 0xFC5F exactly when `ble`). BLE starts on, with
a window of [`BLE_WINDOW_DEFAULT_MIN`] minutes, until the record says
otherwise.
