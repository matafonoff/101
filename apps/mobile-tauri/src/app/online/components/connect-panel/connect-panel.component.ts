import { ChangeDetectionStrategy, Component, inject, signal } from '@angular/core';
import { TranslocoPipe, TranslocoService } from '@jsverse/transloco';

import { StartLocalGameComponent } from '../../../game/components/start-local-game/start-local-game.component';
import { BROWSER_ONLINE_UNSUPPORTED_KEY } from '../../api/browser-online.api';
import { OnlineConnectionStore } from '../../store/online-connection.store';
import { OnlineUserStore } from '../../store/online-user.store';

@Component({
  selector: 'app-connect-panel',
  standalone: true,
  imports: [TranslocoPipe, StartLocalGameComponent],
  templateUrl: './connect-panel.component.html',
  styleUrl: './connect-panel.component.scss',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class ConnectPanelComponent {
  protected readonly _conn = inject(OnlineConnectionStore);
  protected readonly _user = inject(OnlineUserStore);
  readonly #transloco = inject(TranslocoService);

  protected readonly _deviceId = signal<string>('');
  protected readonly _displayName = signal<string>('');

  protected _onDeviceIdInput(ev: Event): void {
    this._deviceId.set((ev.target as HTMLInputElement).value);
  }
  protected _onDisplayNameInput(ev: Event): void {
    this._displayName.set((ev.target as HTMLInputElement).value);
  }

  protected async _onConnect(): Promise<void> {
    await this._conn.connect();
  }

  /** Resolves known error keys (e.g. browser-only online) to translated text. */
  protected _connectionErrorText(): string {
    const e = this._conn.error();
    if (!e) return '';
    return e === BROWSER_ONLINE_UNSUPPORTED_KEY ? this.#transloco.translate(e) : e;
  }

  protected async _onAuthGuest(): Promise<void> {
    const deviceId = this._deviceId() || crypto.randomUUID();
    this._deviceId.set(deviceId);
    await this._user.authGuest(deviceId, this._displayName() || undefined);
  }
}
