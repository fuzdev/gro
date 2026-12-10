// one builtin call that fills past the heap's cap, which no terminate stops:
// 1e8 elements of 8 bytes each, well past the cap of 512 MiB
export default new Array(1e8).fill({}).length;
