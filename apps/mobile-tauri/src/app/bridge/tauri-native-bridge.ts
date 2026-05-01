import { invoke } from '@tauri-apps/api/core';

import { NativeBridge } from './native-bridge';

export class TauriNativeBridge extends NativeBridge {
  public override ping(): Promise<string> {
    return invoke<string>('ping');
  }
}
