import { afterNextRender, ChangeDetectionStrategy, Component, inject, signal } from '@angular/core';
import { TranslocoPipe, TranslocoService } from '@jsverse/transloco';

import { isTauriRuntime } from './bridge/is-tauri-runtime';
import {
  APP_LANG_AUTONYMS,
  APP_LANG_CODES_ISO_SORTED,
  APP_LANG_CODE_SET,
  APP_LOCALE_STORAGE_KEY,
  type AppLangCode,
} from './core/i18n/app-lang-codes';
import { GameTableComponent } from './game/components/game-table/game-table.component';
import { LocalGameStore } from './game/store/local-game.store';
import { OnlinePanelComponent } from './online/components/online-panel/online-panel.component';
import { OnlineConnectionStore } from './online/store/online-connection.store';

@Component({
  selector: 'app-root',
  standalone: true,
  imports: [OnlinePanelComponent, TranslocoPipe, GameTableComponent],
  templateUrl: './app.html',
  styleUrl: './app.scss',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class App {
  readonly #transloco = inject(TranslocoService);
  readonly #onlineConn = inject(OnlineConnectionStore);
  readonly #localGame = inject(LocalGameStore);

  protected readonly _activeLang = this.#transloco.activeLang;
  protected readonly _langCodesSorted = APP_LANG_CODES_ISO_SORTED;
  /** In Tauri: false until the first automatic Zenoh connect attempt finishes (success or failure). */
  protected readonly _shellReady = signal(!isTauriRuntime());
  /** Active local game view — when set, the table is shown below the online shell. */
  protected readonly _localGame = this.#localGame.game;

  constructor() {
    // Locale is applied from `localStorage` in `provideAppI18n()` via `readStoredAppLangOrDefault()`.

    if (isTauriRuntime()) {
      afterNextRender(() => {
        void this.#bootstrapOnlineTransport();
      });
    }
  }

  async #bootstrapOnlineTransport(): Promise<void> {
    try {
      await this.#onlineConn.connect();
    } catch {
      // Server unreachable — user can still use local play from the connection tab.
    } finally {
      this._shellReady.set(true);
    }
  }

  /** Endonym for the language selector (not translated — always in that language). */
  protected _langAutonym(code: AppLangCode): string {
    return APP_LANG_AUTONYMS[code];
  }

  protected _onLangChange(ev: Event): void {
    const el = ev.target as HTMLSelectElement;
    const code = el.value;
    if (APP_LANG_CODE_SET.has(code)) {
      this.#setLang(code as AppLangCode);
    }
  }

  #setLang(code: AppLangCode): void {
    this.#transloco.setActiveLang(code);
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem(APP_LOCALE_STORAGE_KEY, code);
    }
  }
}
