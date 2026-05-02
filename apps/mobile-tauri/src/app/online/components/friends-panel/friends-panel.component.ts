import { ChangeDetectionStrategy, Component, inject, signal } from '@angular/core';
import { TranslocoPipe } from '@jsverse/transloco';

import { FriendStore } from '../../store/friend.store';
import type { OnlineUserProfile } from '../../models';

@Component({
  selector: 'app-friends-panel',
  standalone: true,
  imports: [TranslocoPipe],
  templateUrl: './friends-panel.component.html',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class FriendsPanelComponent {
  protected readonly _friends = inject(FriendStore);

  protected readonly _searchQuery = signal<string>('');

  protected _onQueryInput(ev: Event): void {
    this._searchQuery.set((ev.target as HTMLInputElement).value);
  }

  protected async _onSearch(): Promise<void> {
    await this._friends.searchUsers(this._searchQuery());
  }

  protected async _onSendRequest(user: OnlineUserProfile): Promise<void> {
    await this._friends.sendFriendRequest(user.id);
  }

  protected async _onAccept(user: OnlineUserProfile): Promise<void> {
    await this._friends.respondFriendRequest(user.id, true);
  }

  protected async _onReject(user: OnlineUserProfile): Promise<void> {
    await this._friends.respondFriendRequest(user.id, false);
  }

  protected async _onLoad(): Promise<void> {
    await this._friends.loadFriends();
  }
}
