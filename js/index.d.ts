export type Text = string | Uint8Array;
export type Argument = Text | number | bigint | boolean | null | undefined | RexxObject;
export type Value = Text | null | undefined | RexxObject | Routine;
export interface RexxObject {
  send(message: string, ...args: Argument[]): Value;
  /** Shallow copy of a one-dimensional or empty undimensioned Array. Indices start at zero. */
  toJs(): Value[];
  destroy(): void;
}
export interface Routine extends RexxObject {
  (...args: Argument[]): Value;
}
export interface Members {
  read?: string[];
  write?: string[];
  call?: string[];
}
export interface Session {
  expose(name: string, target: object, members: Members): () => void;
  register(name: string, callback: (...args: (Text | null | undefined)[]) => Text | number | bigint | boolean | null | undefined | void): void;
  runRexx(source: Text, ...args: Argument[]): Value;
  newRoutine(name: string, source: Text): Routine;
  callProgram(path: string, ...args: Argument[]): Value;
  destroy(): void;
}
export interface Options {
  module?: WebAssembly.Module;
  files?: Record<string, Text>;
  env?: Record<string, string>;
  stdin?: Text;
  stdout?: (text: string) => void;
  stderr?: (text: string) => void;
}
export class RexxError extends Error {
  readonly condition: string;
  readonly major: number;
  readonly minor: number;
}
export function loadCorrexxt(options?: Options): Promise<Session>;
