// Reglas propias para schemalint: los nombres se leen completos y dicen qué guardan.

// Abreviaturas de la base de MU Online, y las más comunes en general. Se comparan palabra por palabra: «level» no choca con «lvl».
const PROHIBIDAS = new Set(
  ("memb guid pwd pw sno tel phon appl modi bloc ctl jf zs bs pt banl shiji mr pk gm cw ml dl dk dw mg lv lvl str dex agi vit ene pos dir num nbr cnt qty amt " +
    "idx val tmp flg cfg usr acc acct char chr inv wh itm opt dur exp pts ts dt desc msg src dst").split(" "),
);

function columnas(schemaObject, revisar) {
  for (const tabla of schemaObject.tables) {
    revisar(tabla.name, null, null);
    for (const columna of tabla.columns) revisar(tabla.name, columna.name, columna.expandedType);
  }
}

const sinAbreviaturas = {
  name: "sin-abreviaturas",
  docs: { description: "Los nombres se escriben completos" },
  process({ schemaObject, report }) {
    columnas(schemaObject, (tabla, columna) => {
      const nombre = columna ?? tabla;
      const mala = nombre.split("_").find((palabra) => PROHIBIDAS.has(palabra));
      if (mala) {
        report({
          rule: this.name,
          identifier: [schemaObject.name, tabla, columna].filter(Boolean).join("."),
          message: `«${nombre}» usa la abreviatura «${mala}»: escribir la palabra completa.`,
        });
      }
    });
  },
};

const sufijosPorTipo = {
  name: "sufijos-por-tipo",
  docs: { description: "Las fechas terminan en _at o _until, y los booleanos empiezan con is_, has_ o can_" },
  process({ schemaObject, report }) {
    columnas(schemaObject, (tabla, columna, tipo) => {
      const falla =
        (tipo === "pg_catalog.timestamptz" && !/_(at|until)$/.test(columna) && "una fecha termina en _at o _until") ||
        (tipo === "pg_catalog.bool" && !/^(is|has|can)_/.test(columna) && "un booleano empieza con is_, has_ o can_");
      if (falla) report({ rule: this.name, identifier: `${schemaObject.name}.${tabla}.${columna}`, message: `«${columna}»: ${falla}.` });
    });
  },
};

module.exports = { sinAbreviaturas, sufijosPorTipo };
