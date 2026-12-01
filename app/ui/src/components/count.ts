/** A number and what it counts: "1 repo", "3 repos". */
export const count = (n: number, one: string, many: string) => `${n} ${n === 1 ? one : many}`;
