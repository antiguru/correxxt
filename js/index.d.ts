export type Text = string | Uint8Array;
export type Argument = Text | number | bigint | boolean | null | undefined | RexxObject;
export type Value = Text | null | undefined | RexxObject | Routine;
export type CopyInput = readonly CopyItem[] | { readonly [key: string]: CopyItem };
export type CopyItem = Exclude<Argument, RexxObject> | CopyInput;
export type CopyOutput = CopiedItem[] | { [key: string]: CopiedItem };
export type CopiedItem = Text | null | undefined | CopyOutput;
export interface RexxObject {
  send(message: string, ...args: Argument[]): Value;
  /** Shallow copy of a one-dimensional or empty undimensioned Array. Indices start at zero. */
  toJs(): Value[];
  toJs(options: { deep: true }): CopyOutput;
  destroy(): void;
}
export interface Routine extends RexxObject {
  (...args: Argument[]): Value;
}
export type Member = string | { name: string; result: Members };
export interface Members {
  read?: Member[];
  write?: string[];
  call?: Member[];
}
type HostResult = Text | number | bigint | boolean | null | undefined | void;
type HostArgument = Text | null | undefined;
export interface Session {
  toRexx(value: CopyInput): RexxObject;
  /** Fail all outstanding host Promise calls. True if any were cancelled. */
  cancelPending(): boolean;
  expose(name: string, target: object, members: Members): () => void;
  register(name: string, callback: (...args: HostArgument[]) => HostResult): void;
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
  /** Scalar properties captured by .JS~eventCallback. Defaults to none. */
  eventFields?: string[];
  /** Receives queued handler failures. Defaults to writing the error to stderr. */
  onEventError?: (error: unknown) => void;
}
export class RexxError extends Error {
  readonly condition: string;
  readonly major: number;
  readonly minor: number;
}
export type AsyncArgument = Exclude<Argument, RexxObject> | AsyncRexxObject;
export type AsyncValue = HostArgument | AsyncRexxObject | AsyncRoutine;
export interface AsyncRexxObject {
  send(message: string, ...args: AsyncArgument[]): Promise<AsyncValue>;
  toJs(): Promise<AsyncValue[]>;
  toJs(options: { deep: true }): Promise<CopyOutput>;
  destroy(): void;
}
export interface AsyncRoutine extends AsyncRexxObject {
  (...args: AsyncArgument[]): Promise<AsyncValue>;
}
export interface AsyncSession {
  toRexx(value: CopyInput): Promise<AsyncRexxObject>;
  expose(name: string, target: object, members: Members): () => void;
  register(name: string, callback: (...args: HostArgument[]) => HostResult | PromiseLike<HostResult>): void;
  /** Fail all outstanding host Promise calls. True if any were cancelled. */
  cancelPending(): boolean;
  runRexx(source: Text, ...args: AsyncArgument[]): Promise<AsyncValue>;
  newRoutine(name: string, source: Text): Promise<AsyncRoutine>;
  callProgram(path: string, ...args: AsyncArgument[]): Promise<AsyncValue>;
  destroy(): Promise<void>;
}
export function loadCorrexxt(options: Options & { async: true }): Promise<AsyncSession>;
export function loadCorrexxt(options?: Options & { async?: false }): Promise<Session>;
