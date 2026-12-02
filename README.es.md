# TNTMesh

TNTMesh es un editor de escritorio gratuito y de código abierto de TNTStudios para preparar modelos 3D para impresión en resina y FDM. Procesa los modelos de forma local y funciona sin conexión.

[English](README.md) · [Desarrollo](docs/development.md) · [Hoja de ruta](ROADMAP.md)

![Visor de TNTMesh con la figura de ejemplo separada en dos piezas y la cavidad del conector visible](docs/desktop-preview.jpg)

## Prueba la versión preliminar

Descarga el instalador o el ZIP portable de Windows x64 en [GitHub Releases](https://github.com/TNTStudiosn/TNTMesh/releases). Para usar la edición portable, extrae todo el ZIP y abre `TNTMesh.exe`. Las preferencias se guardan en la carpeta `Data` de esa edición.

1. Importa un STL binario o ASCII. Las coordenadas se interpretan en milímetros. También puedes usar la figura de ejemplo incluida.
2. Selecciona una impresora y revisa su volumen de impresión. En **Transformar** puedes ajustar la posición, rotación, escala o altura final.
3. Abre **Cortar** y traza una línea en el visor, o indica un eje y una posición. Aplica el corte para obtener dos sólidos cerrados y conservar el modelo original en el proyecto.
4. Abre **Conector** y haz clic en una cara del corte, o usa el centro. Ajusta las dimensiones y la holgura por lado, y aplica el conector.
5. En **Inspeccionar**, valida los sólidos visibles. El deslizador de ensamblaje separa las piezas en pantalla y conserva su posición de exportación.
6. Guarda el proyecto autocontenido `.tntmesh` o exporta las piezas como archivos STL binarios para abrirlas en tu slicer.

Gira la vista con el botón derecho, desplázala con el botón central y usa la rueda para acercar o alejar. La barra del visor incluye vistas frontal, lateral derecha, superior e isométrica.

A partir de alpha 3, cambia de **Ensamblaje** a **Camas de impresión** para orientar las piezas. Elige la impresora y la separación mínima, y pulsa **Distribuir** para colocar las piezas visibles en una o más camas. Selecciona una pieza para ajustar su posición y rotación o moverla a otra cama. La exportación de cama usa las posiciones de impresión de la cama activa. La revisión usa huellas rectangulares y el volumen nominal de la impresora. Comprueba los soportes y las trayectorias en el laminador.

En **Laboratorio de calibración**, exporta una espiga de referencia y las cavidades etiquetadas como STL. Imprímelas en vertical, prueba el ajuste y registra el resultado. Elige **Usar impresora y material en el proyecto** para aplicar la holgura medida a nuevos conectores verticales con la misma forma, ancho, largo y holgura axial.

A partir de alpha 6, elige **Precisión dimensional** en el laboratorio para exportar una probeta XYZ grabada. Alinea las marcas X e Y con los ejes del laminador. Tras la impresión y el acabado, usa un calibrador para medir cada brazo entre sus extremos y la altura en el centro. Registra los ejes que mediste para consultar su desviación con esa impresora y ese material.

A partir de alpha 4, selecciona una pieza en **Camas de impresión** y abre **Asignación de impresión** para elegir impresora, material y color. Las piezas sin impresora o material asignado heredan los valores del proyecto. En **Agrupación y valores iniciales** puedes agrupar por material, color y rangos de 25 mm en cada eje. **Distribuir** separa las piezas por impresora y usa el volumen de cada una.

**Exportar cama → Archivo 3MF** guarda cada sólido cerrado como un objeto separado en un mismo archivo. Conserva las posiciones en la cama, los nombres, las etiquetas de material y los colores de vista previa. **Exportar** en **Ensamblaje** conserva las posiciones relativas de las piezas ensambladas. Elige **Piezas STL** para obtener archivos de geometría separados. Configura el proceso de impresión en tu laminador.

A partir de alpha 5, abre **Materiales** y elige una plantilla de resina o filamento. Ingresa las propiedades de tu producto y guarda el perfil. Úsalo como material predeterminado del proyecto o elígelo en **Materiales guardados** dentro de la asignación de una pieza. El proyecto conserva las propiedades asignadas aunque edites la biblioteca. El color del material se muestra en el visor y en la exportación 3MF, salvo que la pieza tenga un color personalizado. En **Laboratorio de calibración**, selecciona un material guardado antes de registrar las pruebas para consultar los resultados en su perfil. La compensación dimensional y el grosor mínimo se guardan como valores de referencia.

**Impresoras** abre el administrador. Crea un perfil FDM o de resina, o duplica uno de fábrica. Configura el volumen, la forma de la cama, el origen, los márgenes y las zonas excluidas. Guarda el perfil y elige **Usar en el proyecto** para aplicarlo al proyecto abierto. **Usar como predeterminada** solo cambia la impresora de los proyectos nuevos. Los perfiles que asignes se guardan dentro del proyecto y también están disponibles por pieza desde **Asignación de impresión**.

Selecciona una pieza con un aviso de cama y usa **Adaptar a la impresora** para probar giros de 90° a su escala actual. La herramienta puede colocar esa pieza en una cama vacía. El ensamblaje y las demás piezas conservan sus posiciones.

En **Texto y SVG**, crea una pieza independiente o elige **Relieve**, **Grabado** o **Incrustación** y haz clic en una superficie. Aplica el diseño antes de cortar el modelo. Una incrustación se exporta como una pieza aparte junto al modelo modificado.

A partir de alpha 6, usa **Formas** para empezar con una caja, esfera, cilindro, cono, toroide, prisma, pirámide, cápsula, tubo, anillo, placa o caja redondeada. Define sus dimensiones y elige **Añadir forma** para crear una malla cerrada sobre la cama. Usa **Transformar** para colocarla y **Exportar** para guardarla como pieza imprimible.

Abre **Booleanos** y elige dos sólidos cerrados visibles. **Dividir objetivo** separa el volumen de la pieza objetivo que queda dentro de la herramienta del que queda fuera. **Extraer región común** conserva también el volumen de la herramienta que queda fuera del objetivo, si existe. Usa **Previsualizar operación** y selecciona el nombre de un resultado para aislarlo. Al aplicar la operación, las piezas resultantes quedan visibles y el proyecto conserva las dos mallas originales.

En la versión de desarrollo, selecciona una pieza en **Transformar** y usa **Duplicar** para colocar una copia a su lado. Abre **Patrón** para crear más copias. El patrón lineal usa un paso en X, Y y Z. El circular usa un centro de giro, un eje y un ángulo. Con un giro de 360°, el original ocupa una posición del círculo. Cada copia se puede mover por separado.

TNTMesh crea copias de recuperación de los cambios sin guardar. Tras un cierre inesperado, elige una copia al iniciar o abre **Proyecto → Recuperar proyecto sin guardar**. El proyecto recuperado se abre como una copia sin guardar.

Esta es una versión preliminar para Windows x64. El corte y los conectores requieren sólidos cerrados con orientación consistente. A partir de alpha 3, puedes colocar varios conectores cilíndricos o hexagonales por corte. El ajuste físico depende de la impresora, el material y la configuración de impresión.

## Compilar desde el código fuente

Instala Rust estable, las herramientas C++ de MSVC, un SDK de Windows y CMake. Ejecuta:

```powershell
cargo run --locked --release -p tntmesh-app
```

El código fuente se distribuye con la licencia [GPL-3.0-or-later](LICENSE).
