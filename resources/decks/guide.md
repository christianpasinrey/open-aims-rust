Cada diapositiva es un lienzo de 1280×720. AIMS pone lo demás: pasar página, pantalla completa, móvil y PDF.

LAYOUT: "portada" (fondo del color de acento, texto abajo), "seccion" (fondo oscuro, para separar partes), "normal".
ETIQUETAS: h1 (solo en portada y seccion), h2 (titular de cada diapositiva), h3, p, ul/ol, table, figure/img, svg, strong.
CLASES: .entradilla (párrafo grande), .columnas (2 o más columnas que en móvil se apilan), .tarjeta, .dato (cifra
grande), .pasos (lista numerada para algo con orden), .apagado (texto secundario), .centro.
COLORES en css o style: var(--fondo), var(--texto), var(--acento), var(--sobre-acento), var(--linea).
Tamaños en em o %, y sin position:absolute: en el móvil las diapositivas se leen una debajo de otra.

MARCADORES (se rellenan con los datos de la oferta; NUNCA escribas precios ni plazos a mano):
{{cliente}} {{oferta.numero}} {{oferta.titulo}} {{validez}} {{iva}} {{total}} {{total_iva}}
{{paquete:1.titulo}} {{paquete:1.descripcion}} {{paquete:1.precio}} {{paquete:1.plazo}} {{paquetes}} (tabla completa)
{{validez}} es una frase: «válida hasta el 3 de enero de 2027» o «sin fecha de caducidad».
IMÁGENES: súbelas con `upload` y usa <img src="{{imagen:ID}}" alt="…">. No se carga nada de fuera.
GRÁFICOS: SVG en línea. No hay JavaScript.

ESCRIBE PARA EL CLIENTE: una idea por diapositiva, en su idioma y sin jerga. El h2 dice la conclusión («Tus pacientes
reservan sin llamar»), no el tema («Módulo de reservas»). Menos de 60 palabras por diapositiva (con más de 150 no se guarda). Entre 6 y 12 en total.
Guion habitual: portada; qué problema tienes hoy; qué proponemos; cómo se verá (capturas); paquetes y precio
({{paquetes}}); plazos; qué necesitamos de ti; siguiente paso. No prometas nada que no esté en la oferta.
