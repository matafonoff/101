import { NativeBridge } from './native-bridge';

export class BrowserNativeBridge extends NativeBridge {
  public override async ping(): Promise<string> {
    return 'pong (browser stub)';
  }
}
