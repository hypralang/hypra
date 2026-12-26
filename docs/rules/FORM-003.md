# FORM-003: form has no button

**Warning**: the page still builds, but this is most likely a mistake.

Without a button, a form can be sent only by pressing Enter in a field, which few people know and which
doesn't work in every form. AI agents look for the button too.

## Fails

```hypra fails
page(title: "Shoes", description: "All our running shoes, from light racers to trail shoes.") {
  h1 "Shoes"
  form("/newsletter", name: "newsletter") {
    field("email", type: Email, label: "Email")
  }
}
```

## Fixed

```hypra passes
page(title: "Shoes", description: "All our running shoes, from light racers to trail shoes.") {
  h1 "Shoes"
  form("/newsletter", name: "newsletter") {
    field("email", type: Email, label: "Email")
    button "Subscribe"
  }
}
```

A button outside the form counts when it names the form's `id`: `button(form: "search") "Search"`. A form with
`method: "get"`, no address and no `field` isn't reported: a script works with it, like a calculator that shows the
result while someone types.
