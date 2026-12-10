# Zéro design system (vendored)

`tokens.json` is a copy of [`B0SEmc/design-system`](https://github.com/B0SEmc/design-system) at
commit `93cf494`. The app's CSS variables are generated from it:

```sh
cd app
npm run tokens   # writes src/styles/tokens.css
```

To update: copy the new `tokens.json` here, run `npm run tokens`, and commit both files.
Component styles that BAIL uses are copied from the design system's `components/bundle.css`
into `app/src/styles/zero.css`; the fonts live in `app/src/fonts/`.
