// more rejections in one drain than a call can take as arguments, the first
// two of them handled before the turn ends, so the third is the one reported
const handled = [Promise.reject(new Error('e0')), Promise.reject(new Error('e1'))];
for (let i = 2; i < 70_000; i++) Promise.reject(new Error('e' + i));
for (const promise of handled) promise.catch(() => {});
export default 1;
