// Reglas de nombres y de diseño del esquema. Las explica ../nombres.md.
module.exports = {
  connection: {
    host: "127.0.0.1",
    port: Number(process.env.PUERTO),
    user: "postgres",
    password: process.env.CLAVE,
    database: "postgres",
  },
  plugins: ["./reglas-de-nombres.js"],
  rules: {
    "name-casing": ["error", "snake"],
    "name-inflection": ["error", "plural"],
    "prefer-identity-to-serial": ["error"],
    "prefer-jsonb-to-json": ["error"],
    "prefer-text-to-varchar": ["error"],
    "prefer-timestamptz-to-timestamp": ["error"],
    "require-primary-key": ["error"],
    "index-referencing-column": ["error"],
    "sin-abreviaturas": ["error"],
    "sufijos-por-tipo": ["error"],
  },
  schemas: [{ name: "public" }],
};
