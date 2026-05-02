export interface OnlineUserProfile {
  readonly id: string;
  readonly username: string;
  readonly displayName: string;
  readonly avatarItemId: string | null;
}

export interface FriendList {
  readonly friends: readonly OnlineUserProfile[];
  readonly incomingRequests: readonly OnlineUserProfile[];
  readonly outgoingRequests: readonly OnlineUserProfile[];
}
