# rgba dans PKLab

Source : https://github.com/portlandhodl/rgba, commit 7fcca2e, licence MPL-2.0 (`LICENSE`). Portage Rust de mGBA.
Caisses reprises : `rgba-core`, `rgba-debugger`, `rgba-gb`, `rgba-gba`. L'interface d'origine (`rgba`) n'est pas reprise.

Corrections apportées, chacune comparée au code C de mGBA :
1. `Timing::next_event` recopié depuis `cpu.next_event` avant `schedule` et `with_timing` (la GBC se bloquait au démarrage).
2. `Timing::until` garde l'échéance d'un événement déjà déclenché (écritures TIMA et TMA).
3. Écriture 16 bits vers la SRAM.
4. Détection de la Flash : adresse `0x0E005555` exacte, et non toute la zone.
5. ROM dont la taille n'est pas une puissance de deux complétée à 32 Mo (plantage).
6. Valeur du BIOS lue après le démarrage sans BIOS.
7. Bordure Super Game Boy : copie de la bonne longueur (plantage).
8. Modèle de console des états sauvegardés : mêmes numéros que mGBA (Cristal repartait en Super Game Boy).
9. Délai d'écriture de la Flash et de l'EEPROM : événement programmé (la sauvegarde des jeux 3G ne finissait jamais).
10. Banque Flash rangée au bit 4 de l'état, comme mGBA.
11. Horloge GBA en heure locale (`local_offset_fn`).
12. Compteurs DMA relus à 0, comme mGBA (`io.c`).
13. `lastPrefetchedPc` remis à zéro à chaque saut, comme mGBA (`memory.c`).
14. `STM` : un cycle par registre écrit, comme mGBA (`STM_LOOP`).
15. `lastPrefetchedPc` inchangé par la DMA et le BIOS émulé, comme mGBA (compteur de cycles nul).
16. `#![allow(warnings)]` en tête de chaque caisse, pour ne pas noyer les vérifications de PKLab.
17. Fond Game Boy, tuiles numérotées de -128 à 127 : numéro décalé de 256 au lieu d'une adresse de base 0x1000, même tuile lue sans débordement (arrêt en mode test).
