import {
  ChangeDetectionStrategy,
  Component,
  computed,
  inject,
} from '@angular/core';
import { TranslocoPipe } from '@jsverse/transloco';

import type { LocalGameViewModel, TurnStatusLevel } from '../../models';
import { LocalGameStore } from '../../store/local-game.store';
import { AvatarComponent } from '../avatar/avatar.component';

/**
 * Shows the current active player's name (and optional avatar) while waiting
 * for their turn.  When the AFK warning/kick window is active and it is the
 * human player's turn, a progress bar and "Stay" button are also rendered.
 * Renders nothing when there is no active game.
 */
@Component({
  selector: 'app-waiting-for',
  standalone: true,
  imports: [AvatarComponent, TranslocoPipe],
  templateUrl: './waiting-for.component.html',
  styleUrl: './waiting-for.component.scss',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class WaitingForComponent {
  readonly #store = inject(LocalGameStore);

  protected readonly _game = this.#store.game;
  protected readonly _turnStatus = this.#store.turnStatus;
  protected readonly _othersThinking = this.#store.othersThinking;

  protected readonly _currentPlayer = computed(() => {
    const game: LocalGameViewModel | null = this._game();
    if (game === null) return null;
    return game.players.find((p) => p.id === game.currentPlayerId) ?? null;
  });

  protected readonly _visible = computed<boolean>(() => {
    const game = this._game();
    if (game === null) return false;
    // Show when: it is not our turn (or others are thinking), OR when we
    // ourselves are AFK-warned — so the countdown and Stay button appear
    // even while it is our own turn.
    return (
      this._othersThinking() ||
      game.currentPlayerId !== game.yourPlayerId ||
      this._level() !== 'normal'
    );
  });

  protected readonly _isOwnTurnAfk = computed<boolean>(() => {
    const game = this._game();
    if (game === null) return false;
    return (
      game.currentPlayerId === game.yourPlayerId && this._level() !== 'normal'
    );
  });

  protected readonly _level = computed<TurnStatusLevel>(() => {
    return this._turnStatus()?.level ?? 'normal';
  });

  protected readonly _progressPct = computed<number>(() => {
    const ts = this._turnStatus();
    if (ts === null || ts.level === 'normal') return 0;
    const remaining = ts.remainingUntilKickMs;
    const window = ts.kickAfterMs - ts.warnAfterMs;
    if (window <= 0) return 100;
    return Math.max(0, Math.min(100, 100 * (1 - remaining / window)));
  });

  protected readonly _canStay = computed<boolean>(
    () => this._turnStatus()?.canStay ?? false,
  );

  protected _onStay(): void {
    void this.#store.keepActive();
  }
}
