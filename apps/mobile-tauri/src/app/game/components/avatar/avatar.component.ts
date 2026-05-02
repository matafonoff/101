import {
  ChangeDetectionStrategy,
  Component,
  computed,
  input,
} from '@angular/core';

/** Colour palette for initials avatars (index derived from name hash). */
const AVATAR_COLORS = [
  '#e57373', '#f06292', '#ba68c8', '#7986cb',
  '#64b5f6', '#4db6ac', '#81c784', '#dce775',
  '#ffb74d', '#ff8a65',
] as const;

/** Simple djb2-inspired hash → colour index. */
function colorForName(name: string): string {
  let h = 5381;
  for (let i = 0; i < name.length; i++) {
    h = (h * 33) ^ name.charCodeAt(i);
    h = h >>> 0;
  }
  return AVATAR_COLORS[h % AVATAR_COLORS.length];
}

/** Uppercase first letter of each word (max 2). */
function initials(name: string): string {
  return name
    .split(/\s+/)
    .slice(0, 2)
    .map((w) => w[0]?.toUpperCase() ?? '')
    .join('');
}

/**
 * Renders a player avatar. When `url` is provided, displays an `<img>`;
 * otherwise renders a coloured circle with the player's initials derived
 * from `name`. The colour is deterministically hashed from `name` so the
 * same player always gets the same colour across renders.
 */
@Component({
  selector: 'app-avatar',
  standalone: true,
  templateUrl: './avatar.component.html',
  styleUrl: './avatar.component.scss',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class AvatarComponent {
  public readonly name = input.required<string>();
  public readonly url = input<string | null>(null);

  protected readonly _initials = computed(() => initials(this.name()));
  protected readonly _color = computed(() => colorForName(this.name()));
}
