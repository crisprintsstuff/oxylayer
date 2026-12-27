# Match OxyPortal's trusted release author and uploaders, including on reruns.
.tag_name == $tag and .draft == false and .author.id == 3594146 and
all(.assets[] | select(.name | endswith(".portalapp"));
    .state == "uploaded" and
    (.uploader.id == 3594146 or .uploader.id == 41898282))
