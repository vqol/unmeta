.class public LT;
.super Ljava/lang/Object;

.field public static table:[I

.method public static show([I)Ljava/lang/String;
    .locals 3
    const/4 v1, 0x0
    aget v0, p0, v1
    invoke-static {v0}, Ljava/lang/Integer;->toString(I)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static test(I)V
    .locals 4
    const/4 v1, 0x1
    new-array v0, v1, [I
    const/4 v1, 0x0
    const/16 v2, 0x141
    aput v2, v0, v1
    sput-object v0, LT;->table:[I
    sget-object v3, LT;->table:[I
    aput p0, v3, v1
    invoke-static {v0}, LT;->show([I)Ljava/lang/String;
    return-void
.end method
