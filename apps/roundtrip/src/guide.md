# Roundtrip: how to describe an API

Roundtrip shows a project's HTTP API to a person: every endpoint, inputs they can send, and flows
that go through several calls. You read the code and write the description. Roundtrip checks it,
stores it and shows it at once in the window.

## Steps

1. Run `roundtrip --list` in the project folder. It names the projects that exist.
2. Find every route in the code. Read the handlers, their validation and their responses. Never
   guess: leave a field out when the code does not say it.
3. Write JSON as below and save it: `roundtrip --save < api.json`, in the project folder. The first
   save makes the project. Later saves send only what changed. For a big API save group by group.
   A project with an OpenAPI file starts faster with `roundtrip --import <file or URL>`. Then add
   what it lacks: sources, cases and flows.
4. `--save` prints the files that still need a look. Read them and save what changed. When a file
   changed but its endpoints did not, name it in `seen`.
5. Try it when a local server runs: `roundtrip --run <flow id>` and `roundtrip --cases "POST /orders"`.

## Format

Every field is optional, except the ones marked *.

```json
{
  "name": "Kohvik API",
  "about": "Menu and orders of a small café.",
  "watch": ["src/routes"],
  "servers": [
    { "name": "Local", "url": "http://localhost:3000" },
    { "name": "Live", "url": "https://api.kohvik.ee", "live": true }
  ],
  "headers": { "Authorization": "Bearer {{token}}" },
  "values": [{ "name": "token", "about": "Log in fills it", "secret": true }],
  "endpoints": [
    {
      "method": "POST",
      "path": "/orders",
      "name": "Create an order",
      "group": "Orders",
      "about": "Takes stock at once. The order waits 15 minutes for its payment.",
      "source": "src/routes/orders.ts:42",
      "auth": true,
      "params": [
        { "name": "notify", "in": "query", "type": "boolean", "about": "Sends an e-mail", "example": "true" }
      ],
      "body": {
        "type": "json",
        "fields": [
          { "name": "items[].productId", "type": "integer", "required": true },
          { "name": "items[].count", "type": "integer", "required": true, "about": "1 to 20" }
        ],
        "example": { "items": [{ "productId": 3, "count": 2 }] }
      },
      "responses": [
        { "status": 201, "about": "The new order", "fields": [{ "name": "total", "type": "integer", "required": true, "about": "In cents" }], "example": { "id": 118, "total": 760 } },
        { "status": 422, "about": "A product is sold out or unknown" }
      ],
      "cases": [
        { "name": "Two flat whites", "expect": 201 },
        { "name": "Empty order", "body": { "items": [] }, "expect": 422 }
      ],
      "save": { "orderId": "body.id" }
    }
  ],
  "flows": [
    {
      "id": "checkout",
      "name": "Buy a coffee",
      "about": "From the menu to a paid order.",
      "steps": [
        {
          "call": "POST /orders",
          "note": "The basket becomes an order",
          "body": { "items": [{ "productId": 3, "count": 2 }] },
          "expect": 201,
          "inside": [
            { "to": "Database", "does": "Locks the stock and adds the order" },
            { "to": "Stripe", "does": "Makes a payment intent" }
          ]
        }
      ]
    }
  ],
  "remove": ["GET /old", "old-flow"],
  "seen": ["src/routes/index.ts"]
}
```

- **watch**: files and folders, relative to the project, where routes live. A new or changed file
  there means that the description may be old.
- **servers**: `live`* on every server with real users. Nothing but reads goes there without the
  person's click. The person can add servers of their own.
- **headers**: sent with every endpoint that has `auth`.
- **values**: names for `{{name}}`, which works in headers, params and bodies. Never write a real
  password, token or key here. The person types it in the window, and it stays on their computer. `{{$random}}` is a new number in
  every call, and the same one in all steps of a flow: `mari+{{$random}}@example.com`. A value alone
  in quotes keeps its type: `"{{orderId}}"` becomes `118`.
- **endpoints**: `method`* and `path`* together name an endpoint. Write path params as `{id}`, also
  when the framework writes `:id`. `source` is `file:line`. Saving an endpoint replaces all of it.
- **params**: `name`* and `in`* (`path`, `query` or `header`). `options` lists the allowed values.
- **body**: `type` is `json` (default), `form`, `multipart` or `text`. The example of a form is an
  object. A multipart value like `@/path/photo.jpg` sends that file. Field names are paths:
  `address.city`, `items[].count`.
- **responses**: `status`*. `fields` describe the answer, with names like in the body.
- **cases**: inputs worth a try, each with the status you `expect`*. Start with the one that works,
  then the ones the code refuses: a missing field, a wrong type, somebody else's id, no login
  (`"auth": false`). What a case leaves out in `params` and `body` comes from the examples of the
  required params and the body. `null` leaves a param out. Two to six per endpoint.
- **save**: a value to keep from the answer: `body.data.id`, `body.items[0].id`, `header.location`,
  or `cookie.session`. Give it to the login endpoint. Roundtrip then calls that endpoint by itself when a header lacks its
  value.
- **flows**: `id`* and `name`*. A step is a `call`* to an endpoint, with its own `params`, `body`, `auth`,
  `expect` and `save`. `inside` tells what the handler does before it answers, in order: the
  database, a queue, another service. Take it from the code. Make a flow for each thing people do
  with the API: sign up, buy, cancel. Three to eight steps.

Texts are for a person who sees the API for the first time: short, plain, no code.
