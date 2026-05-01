import { TestBed } from '@angular/core/testing';

import { card } from '../../testing/test-utils';

import { CardComponent } from './card.component';

const setup = () => {
  const fixture = TestBed.createComponent(CardComponent);
  return fixture;
};

describe('CardComponent', () => {
  it('renders rank label and suit glyph', () => {
    const fixture = setup();
    fixture.componentRef.setInput('card', card('a', 'hearts', 'queen'));
    fixture.detectChanges();

    const button = fixture.nativeElement.querySelector('button.card');
    expect(button.textContent).toContain('Q');
    expect(button.textContent).toContain('\u2665');
    expect(button.classList.contains('card--red')).toBe(true);
  });

  it('emits cardClicked when clicked and not disabled', () => {
    const fixture = setup();
    fixture.componentRef.setInput('card', card('a', 'spades', 'six'));
    fixture.detectChanges();

    const seen: string[] = [];
    fixture.componentInstance.cardClicked.subscribe((c) => seen.push(c.id));

    fixture.nativeElement.querySelector('button.card').click();
    expect(seen).toEqual(['a']);
  });

  it('does not emit when disabled', () => {
    const fixture = setup();
    fixture.componentRef.setInput('card', card('a', 'spades', 'six'));
    fixture.componentRef.setInput('disabled', true);
    fixture.detectChanges();

    const seen: string[] = [];
    fixture.componentInstance.cardClicked.subscribe((c) => seen.push(c.id));

    const button: HTMLButtonElement = fixture.nativeElement.querySelector('button.card');
    expect(button.disabled).toBe(true);
    button.click();
    expect(seen).toEqual([]);
  });
});
