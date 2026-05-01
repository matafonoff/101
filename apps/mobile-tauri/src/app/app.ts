import { ChangeDetectionStrategy, Component, inject } from '@angular/core';

import { GameTableComponent } from './game/components/game-table/game-table.component';
import { StartLocalGameComponent } from './game/components/start-local-game/start-local-game.component';
import { LocalGameStore } from './game/store/local-game.store';

@Component({
  selector: 'app-root',
  standalone: true,
  imports: [GameTableComponent, StartLocalGameComponent],
  templateUrl: './app.html',
  styleUrl: './app.scss',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class App {
  readonly #store = inject(LocalGameStore);

  protected readonly _hasGame = this.#store.game;
}
