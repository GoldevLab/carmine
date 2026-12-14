# Carmine

Hold'em heads-up. La mesa la dibuja el motor de Astral Clash. El contrato de Cairo cobra la mano.

La pantalla manda una acción: no ir, pasar, igualar, subir, mitad, pozo o all in. No manda cartas, ni el pozo, ni un ganador.

La mesa online está en https://carmine-poker.fly.dev. Para entrar con dinero se conecta Ready y el stack es todo el STRK de esa wallet; esa mesa todavía no firma transferencias, porque el contrato no custodia el token. La demo contra Noir usa 1000 fichas de prueba y no pide la wallet. El contrato sigue en local.

## Cómo se cierra una mano

Los dos jugadores comprometen `poseidon(semilla, sal)` antes de apostar. El hash 0 se rechaza. En el showdown cada uno revela la suya. El contrato recomputa el hash, baraja con las dos semillas y paga al evaluador. Un fold paga sin abrir las cartas.

En una L2 pública, la baraja no se calcula en la transacción de reparto: el rastro la dejaría a la vista. Por eso las cartas no se guardan en el modelo. La mesa local, dentro del motor, sí las muestra, porque las dos semillas viven en ese proceso y la interfaz no puede editarlas.

## Jugar

```bash
cd client
cargo run -p carmine --offline
```

F no ir · C o espacio pasar/igualar · R subir · H mitad · P pozo · A all in · N o enter la mano siguiente · Esc salir.

## Contrato

```bash
cd contracts
export PATH="$HOME/.asdf/shims:$PATH"
sozo test
```

`dojo_dev.toml` apunta a Katana local. No está desplegado.
