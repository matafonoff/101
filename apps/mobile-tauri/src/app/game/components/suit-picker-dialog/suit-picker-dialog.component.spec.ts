import { TestBed } from '@angular/core/testing';

import { provideTestI18n } from '../../../core/i18n/test-i18n.providers';
import type { Suit } from '../../models';

import { SuitPickerDialogComponent } from './suit-picker-dialog.component';

describe('SuitPickerDialogComponent', () => {
  beforeEach(() => {
    TestBed.configureTestingModule({
      providers: [...provideTestI18n()],
    });
  });

  it('does not render markup when closed', () => {
    const fixture = TestBed.createComponent(SuitPickerDialogComponent);
    fixture.componentRef.setInput('open', false);
    fixture.detectChanges();
    expect(fixture.nativeElement.querySelector('.suit-picker-dialog')).toBeNull();
  });

  it('renders four suit options when open', () => {
    const fixture = TestBed.createComponent(SuitPickerDialogComponent);
    fixture.componentRef.setInput('open', true);
    fixture.detectChanges();
    const options = fixture.nativeElement.querySelectorAll('.suit-picker-dialog__option');
    expect(options.length).toBe(4);
  });

  it('emits the chosen suit on click', () => {
    const fixture = TestBed.createComponent(SuitPickerDialogComponent);
    fixture.componentRef.setInput('open', true);
    fixture.detectChanges();

    const seen: Suit[] = [];
    fixture.componentInstance.suitPicked.subscribe((s) => seen.push(s));

    const buttons: HTMLButtonElement[] = Array.from(
      fixture.nativeElement.querySelectorAll('.suit-picker-dialog__option'),
    );
    buttons[2].click();
    expect(seen).toEqual(['hearts']);
  });

  it('emits cancel on cancel click', () => {
    const fixture = TestBed.createComponent(SuitPickerDialogComponent);
    fixture.componentRef.setInput('open', true);
    fixture.detectChanges();

    let cancels = 0;
    fixture.componentInstance.cancelled.subscribe(() => {
      cancels += 1;
    });

    const cancel: HTMLButtonElement = fixture.nativeElement.querySelector(
      '.suit-picker-dialog__cancel',
    );
    cancel.click();
    expect(cancels).toBe(1);
  });
});
