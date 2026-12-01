How soon a sleepy end device polls its parent after it sent a frame that
waits for an answer (an APS acknowledgement, a ZDO or ZCL response), 100 ms:
by then the parent has had the time to receive the answer and hold it for
the child. While the answer is awaited the device polls at its fast rate,
at least every 3 s.
