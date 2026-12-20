# anySonar submarine cable candidates

The bundled catalogue in `src/sea_cables.rs` contains selected announced
landing pairs. Landing coordinates are approximate geographical points; the
intermediate waypoints are schematic and independently drawn. No surveyed cable
geometry or external map tiles are included. The catalogue is incomplete, is
not a live cable status service and makes no claim about traffic actually using
any of the listed cables.

Public sources for the landing pairs:

- MAREA: https://news.microsoft.com/announcement/cross-atlantic-cable-deployed/
- Dunant: https://cloud.google.com/blog/products/infrastructure/googles-dunant-subsea-cable-is-now-ready-for-service
- Grace Hopper: https://blog.google/company-news/inside-google/around-the-globe/google-europe/united-kingdom/our-grace-hopper-subsea-cable-has-landed-uk/
- Amitié: https://www.berec.europa.eu/system/files/2023-09/Microsoft.pdf
- SACS: https://www.ce.gov.br/etice/2017/08/09/angola-ceara-passa-a-ser-referencia-em-conectividade-no-atlantico-sul/
- Curie: https://nuevo.leychile.cl/servicios/Consulta/Exportar?exportar_con_notas_al_pie=False&exportar_con_notas_bcn=False&exportar_con_notas_originales=False&exportar_formato=pdf&hddResultadoExportar=1143533.2020-03-17.0.0%23&nombrearchivo=Decreto-254_17-MAR-2020&radioExportar=Normas
- FASTER: https://www.nec.com/en/press/201606/global_20160629_02.html
- Equiano: https://seacom.co.za/news/seacom-goes-live-on-equiano-subsea-cable-SA
- INDIGO West: https://sub.co/indigo-west

Methodology background:

- Livadariu, Elmokashfi and Smaragdakis, *Tracking submarine cables in the wild*,
  Computer Networks 242 (2024), 110234, https://doi.org/10.1016/j.comnet.2024.110234
- APNIC, https://blog.apnic.net/2019/04/05/untangling-the-worldwide-mesh-of-undersea-cables/

The local heuristic uses adjacent located hops, DNS location hints and RTT
plausibility. It omits the research methodology's historical, multi-vantage
point and ownership checks. A candidate is a possibility, and missing candidates
are inconclusive. Several cables may share the same landing region.
