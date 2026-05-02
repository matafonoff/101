# Angular — code conventions (mobile-tauri)

These rules apply to `apps/mobile-tauri/src/app` unless a stage doc overrides them.

## Dependency injection

1. **Only `inject()` for dependencies**  
   Resolve dependencies **only** with the `inject()` function (field initialisers at class top, or inside factory/`runInInjectionContext` when appropriate). **Do not** use constructor-parameter injection for Angular DI tokens.

2. **No `@Injectable()` when using `inject()` + explicit registration**  
   If the class lists its dependencies exclusively via `inject(...)` and is registered through **`ApplicationConfig.providers`** (including `{ provide: Token, useClass: Impl }`, `useFactory`, or a bare `Impl` entry such as `providers: [MyStore]`), **do not** add `@Injectable()` or `providedIn`.  
   Prefer **`providers: [MyStore]`** (or a dedicated `provideMyStore()` helper) over `@Injectable({ providedIn: 'root' })` so registration stays explicit.

3. **`inject()` field placement**  
   All fields initialized with `inject(...)` must appear **at the top** of the class body, before other fields and methods (after `static` members if any).

## Visibility and naming

4. **Private state**  
   Use **ECMAScript private fields** (`#name`), not the `private` keyword.

5. **Template API on components**  
   Fields and methods referenced **only from the template** must be **`protected`** and prefixed with **`_`** (e.g. `_onSubmit()`, `_title`).  
   Public API used from TypeScript only stays `public` / package-private as appropriate; do not use `_` for members never used in templates.

## Side effects (signals / `effect`)

6. **No separate fields for `effect()`**  
   Do not store `effect(...)` in a class field. Run `effect(...)` (and similar reactive setup) **inside the constructor** (or an intentionally named private `#setupEffects()` called once from the constructor) so lifecycle is obvious.

## Testing

7. **Components, directives, services**  
   Every Angular **component**, **directive**, and **service** must have a **co-located** `*.spec.ts` that exercises meaningful behaviour (not empty stubs).  
   When the workspace adds or enables the unit-test builder (e.g. Vitest/Karma via `@angular/build`), new artefacts must include tests in the same change where feasible.

## Stack reminders (unchanged)

- Standalone components only; no NgModules.
- Signals for component/store state where applicable.
- SCSS with BEM naming.
- All TypeScript control-flow blocks use braces.

## i18n

See [`i18n_translations.md`](./i18n_translations.md): new UI copy must ship with keys in **all** `public/i18n/*.json` locales.
