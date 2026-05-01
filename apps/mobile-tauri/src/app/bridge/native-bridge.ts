export abstract class NativeBridge {
  public abstract ping(): Promise<string>;
}
