# Carmine

Hold'em de hasta nueve jugadores. La mesa la dibuja el motor de Astral Clash. La mano en vivo la resuelve la mesa local del cliente: reparte, apuesta y paga con el proceso que muestra las cartas.

La pantalla manda una acción: no ir, pasar, igualar, subir, mitad, pozo o all in. No manda cartas, ni el pozo, ni un ganador.

La mesa está en https://carmine-poker.fly.dev. La entrada tiene tres botones. Sepolia conecta Ready en la testnet y el stack usa el STRK de prueba de esa cuenta; esa mesa todavía no firma transferencias, porque el contrato no está publicado. On-chain explica la apertura por jugador y no cobra hasta que el mundo esté en la red. La demo sienta nueve jugadores, cada uno con un avatar de VRMedia elegido al azar, y usa 1000 fichas de prueba sin pedir la wallet. Si una pila de la demo queda en cero, solo esa pila vuelve a 1000.

Cuando el mundo esté publicado, quien abre una mesa paga el gas, 2 STRK de apertura y su buy-in. Cada asiento, hasta nueve, deposita el mismo buy-in. El anfitrión abre la mano cuando hay al menos dos. El décimo jugador no entra. De cada pot se aparta un 5%: el 60% de ese corte es para quien abrió la mesa y el 40% para la wallet de desarrollo `0x01216C638b9FeE4A5882ef1ba60d6Fc874ecD0E306F5Ed550BbDB2F8d1A0e728`. El cash out devuelve el stack que quede.

## Cómo cierra una mano la mesa local

Cada mano sale de dos semillas del proceso. El showdown abre las manos que siguen en la mesa. Un fold deja el pozo sin abrir las manos retiradas. El contrato de Cairo en `contracts` repite ese cierre para hasta nueve asientos: cada jugador sentado compromete `poseidon(semilla, sal)`, el hash 0 se rechaza, y en el showdown el contrato recomputa el hash, baraja y paga. También custodia el buy-in, cobra la apertura y reparte el corte del pot. Ese contrato no es la mesa publicada.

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

`dojo_dev.toml` apunta a Katana local. No está desplegado en Sepolia ni en mainnet. Declarar las cuatro clases de Carmine, con el gas de hoy, sale en unos 50,6 STRK en Sepolia y unos 45,9 STRK en mainnet. Ese declare es único. Abrir cada mesa después lo paga el jugador que la crea.
